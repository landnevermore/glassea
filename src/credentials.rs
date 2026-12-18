//! Passwort-Import aus Firefox (NSS key4.db + logins.json) und eigener Credential-Store.
//!
//! NSS-SDR-Schema (PBES2): k = SHA1(globalSalt || Master-Passwort),
//! PBKDF2-HMAC-SHA256(k, entrySalt, iterations) -> AES-256-CBC; IV = 0x04 0x0e || 14 Bytes.
use aes::Aes256;
use cbc::cipher::{
    block_padding::{NoPadding, Pkcs7},
    BlockModeDecrypt, KeyIvInit,
};
use pbkdf2::pbkdf2_hmac_array;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::path::Path;
use zeroize::Zeroize;

type Aes256CbcDec = cbc::Decryptor<Aes256>;

const OID_PBES2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0d];
const OID_PBKDF2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x05, 0x0c];
const OID_AES256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2a];
const PASSWORD_CHECK: &[u8] = b"password-check";

pub struct Login {
    pub origin: String,
    pub user: String,
    pub pass: String,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.user.zeroize();
        self.pass.zeroize();
    }
}

// --- minimaler DER-Reader -------------------------------------------------

struct Der<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Der<'a> {
    fn new(b: &'a [u8]) -> Self {
        Der { b, pos: 0 }
    }
    fn tlv(&mut self) -> Option<(u8, &'a [u8])> {
        let tag = *self.b.get(self.pos)?;
        self.pos += 1;
        let mut len = *self.b.get(self.pos)? as usize;
        self.pos += 1;
        if len & 0x80 != 0 {
            let n = len & 0x7f;
            // Mehr als usize-Bytes ergeben keine gültige Länge - ablehnen statt überlaufen.
            if n == 0 || n > 8 {
                return None;
            }
            len = 0;
            for _ in 0..n {
                len = len.checked_mul(256)?.checked_add(*self.b.get(self.pos)? as usize)?;
                self.pos += 1;
            }
        }
        let end = self.pos.checked_add(len)?;
        let v = self.b.get(self.pos..end)?;
        self.pos = end;
        Some((tag, v))
    }
    fn expect(&mut self, tag: u8) -> Option<&'a [u8]> {
        let (t, v) = self.tlv()?;
        (t == tag).then_some(v)
    }
    fn seq(&mut self) -> Option<Der<'a>> {
        Some(Der::new(self.expect(0x30)?))
    }
    fn oid(&mut self) -> Option<&'a [u8]> {
        self.expect(0x06)
    }
    fn octets(&mut self) -> Option<&'a [u8]> {
        self.expect(0x04)
    }
    fn integer(&mut self) -> Option<u32> {
        let v = self.expect(0x02)?;
        if v.len() > 4 {
            return None;
        }
        Some(v.iter().fold(0u32, |a, b| (a << 8) | *b as u32))
    }
}

// --- NSS-Entschlüsselung ---------------------------------------------------

struct Pbe {
    salt: Vec<u8>,
    iterations: u32,
    iv: Vec<u8>,
    ciphertext: Vec<u8>,
}

/// EncryptedData: SEQUENCE { SEQUENCE(PBES2-AlgId), OCTET STRING(ciphertext) }
fn parse_pbe(blob: &[u8]) -> Option<Pbe> {
    let mut outer = Der::new(blob).seq()?;
    let mut alg = outer.seq()?;
    if alg.oid()? != OID_PBES2 {
        return None;
    }
    let mut params = alg.seq()?;
    let mut kdf = params.seq()?;
    if kdf.oid()? != OID_PBKDF2 {
        return None;
    }
    let mut kdf_params = kdf.seq()?;
    let salt = kdf_params.octets()?.to_vec();
    let iterations = kdf_params.integer()?;
    // Grenze gegen manipulierte/defekte key4.db: PBKDF2 mit Milliarden Runden friert ein.
    if iterations == 0 || iterations > 1_000_000 {
        return None;
    }
    // PRF-OID wird ignoriert: NSS-SDR nutzt für AES immer PBKDF2-HMAC-SHA256.
    let mut enc = params.seq()?;
    if enc.oid()? != OID_AES256_CBC {
        return None;
    }
    let mut iv = vec![0x04, 0x0e];
    iv.extend_from_slice(enc.octets()?);
    Some(Pbe {
        salt,
        iterations,
        iv,
        ciphertext: outer.octets()?.to_vec(),
    })
}

fn derive_key(p: &Pbe, global_salt: &[u8], password: &[u8]) -> [u8; 32] {
    let mut h = Sha1::new();
    h.update(global_salt);
    h.update(password);
    let mut k = h.finalize();
    let key = pbkdf2_hmac_array::<Sha256, 32>(&k, &p.salt, p.iterations);
    k.as_mut_slice().zeroize();
    key
}

fn decrypt_nopad(key: &[u8], iv: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    let mut buf = ct.to_vec();
    let n = Aes256CbcDec::new_from_slices(key, iv)
        .ok()?
        .decrypt_padded::<NoPadding>(&mut buf)
        .ok()?
        .len();
    buf.truncate(n);
    Some(buf)
}

fn decrypt_pkcs7(key: &[u8], iv: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0u8; ct.len()];
    let n = Aes256CbcDec::new_from_slices(key, iv)
        .ok()?
        .decrypt_padded_b2b::<Pkcs7>(ct, &mut out)
        .ok()?
        .len();
    out.truncate(n);
    Some(out)
}

/// Login-Feld: SEQUENCE { OCTETSTRING keyId, SEQUENCE { OID cipher, OCTETSTRING iv }, OCTETSTRING ct }
/// `key_id` muss zum id der nssPrivate-Zeile passen, sonst kann Padding zufällig "gültig" sein.
fn decrypt_login_field(b64: &str, master_key: &[u8], key_id: &[u8]) -> Option<String> {
    use base64::Engine;
    let der = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let mut outer = Der::new(&der).seq()?;
    if outer.octets()? != key_id {
        return None;
    }
    let mut alg = outer.seq()?;
    if alg.oid()? != OID_AES256_CBC {
        return None;
    }
    let iv = alg.octets()?;
    let ct = outer.octets()?;
    String::from_utf8(decrypt_pkcs7(master_key, iv, ct)?).ok()
}

/// Entschlüsselt Firefox-Logins. Master-Passwort wird nicht unterstützt (leeres Passwort).
pub fn import_firefox(profile: &Path) -> Result<Vec<Login>, String> {
    let key4 = profile.join("key4.db");
    let logins_json = profile.join("logins.json");
    if !key4.exists() || !logins_json.exists() {
        return Err("key4.db/logins.json fehlen".into());
    }
    // Größenlimit: riesige/manipulierte Dateien nicht in den Parser geben.
    for f in [&key4, &logins_json] {
        if std::fs::metadata(f).map(|m| m.len()).unwrap_or(0) > 100 * 1024 * 1024 {
            return Err("Datei zu groß - Import abgebrochen".into());
        }
    }
    // Kopie, weil Firefox die DB im Betrieb offen hält; der Guard löscht sie auf
    // jedem Pfad (auch Fehler) und der PID-Pfad schützt vor Parallel-Instanzen.
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let tmp = TempDir(std::env::temp_dir().join(format!("profox-key4-{}", std::process::id())));
    std::fs::create_dir_all(&tmp.0).map_err(|e| e.to_string())?;
    std::fs::copy(&key4, tmp.0.join("key4.db")).map_err(|e| e.to_string())?;
    let conn = rusqlite::Connection::open(tmp.0.join("key4.db")).map_err(|e| e.to_string())?;
    let (global_salt, item2): (Vec<u8>, Vec<u8>) = conn
        .query_row("SELECT item1, item2 FROM metadata WHERE id = 'password'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| e.to_string())?;
    let check_pbe = parse_pbe(&item2).ok_or("metadata item2 nicht parsebar")?;
    let check_key = derive_key(&check_pbe, &global_salt, b"");
    let check = decrypt_nopad(&check_key, &check_pbe.iv, &check_pbe.ciphertext)
        .ok_or("password-check Entschlüsselung fehlgeschlagen")?;
    if !check.starts_with(PASSWORD_CHECK) {
        return Err("Primary Password gesetzt - Import nicht möglich".into());
    }
    let mut stmt = conn.prepare("SELECT id, a11 FROM nssPrivate").map_err(|e| e.to_string())?;
    let candidates: Vec<(Vec<u8>, Vec<u8>)> = stmt
        .query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?)))
        .map_err(|e| e.to_string())?
        .flatten()
        .take(16) // Grenze: jeder Kandidat kostet eine volle PBKDF2-Ableitung
        .collect();
    drop(stmt);
    drop(conn);

    let raw = std::fs::read_to_string(&logins_json).map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let entries: Vec<(String, String, String)> = json["logins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            Some((
                l["hostname"].as_str()?.to_string(),
                l["encryptedUsername"].as_str()?.to_string(),
                l["encryptedPassword"].as_str()?.to_string(),
            ))
        })
        .filter(|(h, _, _)| h.starts_with("http"))
        .collect();

    // Mehrere nssPrivate-Kandidaten: nur übernehmen, wenn keyId passt und ALLE
    // Einträge entschlüsseln - ein einzelner PKCS7-Zufallstreffer reicht nicht.
    for (key_id, a11) in candidates {
        let Some(pbe) = parse_pbe(&a11) else { continue };
        let mut key = derive_key(&pbe, &global_salt, b"");
        let dec = decrypt_nopad(&key, &pbe.iv, &pbe.ciphertext);
        key.zeroize();
        let Some(mut mk) = dec else { continue };
        mk.truncate(32);
        let out: Vec<Login> = entries
            .iter()
            .filter_map(|(h, u, p)| {
                Some(Login {
                    origin: h.clone(),
                    user: decrypt_login_field(u, &mk, &key_id)?,
                    pass: decrypt_login_field(p, &mk, &key_id)?,
                })
            })
            .collect();
        mk.zeroize();
        if !entries.is_empty() && out.len() == entries.len() {
            return Ok(out);
        }
    }
    Err("kein passender Master-Key gefunden".into())
}

// --- Store (DPAPI-geschützt) ----------------------------------------------

#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        if encrypt {
            CryptProtectData(&input, None, None, None, None, 0, &mut output).ok()?;
        } else {
            CryptUnprotectData(&mut input, None, None, None, None, 0, &mut output).ok()?;
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as *mut core::ffi::c_void)));
        Some(out)
    }
}

// PROFOX ist auf WebView2/Windows ausgelegt: ohne DPAPI wird nichts im Klartext gespeichert.
#[cfg(not(windows))]
fn dpapi(_data: &[u8], _encrypt: bool) -> Option<Vec<u8>> {
    None
}

pub fn load_store(path: &Path) -> Result<Vec<Login>, String> {
    // Fehlende Datei = Erststart (leer ok). Jeder andere Fehler darf NICHT als
    // "leerer Store" gelten, sonst überschreibt der nächste Save echte Passwörter.
    if !path.exists() {
        return Ok(vec![]);
    }
    let blob = std::fs::read(path).map_err(|e| format!("Store lesen: {e}"))?;
    let mut plain = dpapi(&blob, false).ok_or("Store entschlüsseln fehlgeschlagen (DPAPI)")?;
    let parsed = serde_json::from_slice::<Vec<(String, String, String)>>(&plain);
    plain.zeroize();
    let v = parsed.map_err(|e| format!("Store parsen: {e}"))?;
    Ok(v.into_iter().map(|(origin, user, pass)| Login { origin, user, pass }).collect())
}

pub fn save_store(path: &Path, logins: &[Login]) {
    let v: Vec<(&str, &str, &str)> =
        logins.iter().map(|l| (l.origin.as_str(), l.user.as_str(), l.pass.as_str())).collect();
    let Ok(mut json) = serde_json::to_vec(&v) else { return };
    let blob = dpapi(&json, true);
    json.zeroize();
    let Some(blob) = blob else { return };
    // Atomar: Temp-Datei + Rename, damit ein Crash den Store nicht trunkiert.
    let tmp = path.with_extension("dat.tmp");
    if std::fs::write(&tmp, &blob).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn merge(existing: &mut Vec<Login>, imported: Vec<Login>) {
    for mut l in imported {
        // Geändertes Passwort aus Firefox aktualisieren, statt den alten Stand zu behalten.
        if let Some(e) = existing.iter_mut().find(|e| e.origin == l.origin && e.user == l.user) {
            e.pass = std::mem::take(&mut l.pass);
        } else {
            existing.push(l);
        }
    }
}
