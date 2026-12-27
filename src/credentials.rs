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
pub(crate) fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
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
pub(crate) fn dpapi(_data: &[u8], _encrypt: bool) -> Option<Vec<u8>> {
    None
}

// --- Adress-Profil (DPAPI wie der Passwort-Store) --------------------------

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Address {
    pub first: String,
    pub last: String,
    pub email: String,
    pub phone: String,
    pub street: String,
    pub zip: String,
    pub city: String,
    pub country: String,
}

impl Address {
    pub fn is_empty(&self) -> bool {
        [&self.first, &self.last, &self.email, &self.phone, &self.street, &self.zip, &self.city, &self.country]
            .iter()
            .all(|s| s.is_empty())
    }
}

pub fn load_address(path: &Path) -> Result<Address, String> {
    if !path.exists() {
        return Ok(Address::default());
    }
    let blob = std::fs::read(path).map_err(|e| format!("Adress-Profil lesen: {e}"))?;
    let mut plain = dpapi(&blob, false).ok_or("Adress-Profil entschlüsseln fehlgeschlagen (DPAPI)")?;
    let parsed = serde_json::from_slice::<Address>(&plain);
    plain.zeroize();
    parsed.map_err(|e| format!("Adress-Profil parsen: {e}"))
}

pub fn save_address(path: &Path, addr: &Address) -> Result<(), String> {
    let mut json = serde_json::to_vec(addr).map_err(|e| format!("Adress-Profil serialisieren: {e}"))?;
    let blob = dpapi(&json, true);
    json.zeroize();
    let Some(blob) = blob else { return Err("Adress-Profil verschlüsseln fehlgeschlagen (DPAPI)".into()) };
    // Atomar wie der Passwort-Store.
    let tmp = path.with_extension("dat.tmp");
    if let Err(e) = std::fs::write(&tmp, &blob) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Adress-Profil schreiben: {e}"));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Adress-Profil ersetzen: {e}")
    })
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

pub fn save_store(path: &Path, logins: &[Login]) -> Result<(), String> {
    let v: Vec<(&str, &str, &str)> =
        logins.iter().map(|l| (l.origin.as_str(), l.user.as_str(), l.pass.as_str())).collect();
    let mut json = serde_json::to_vec(&v).map_err(|e| format!("Store serialisieren: {e}"))?;
    let blob = dpapi(&json, true);
    json.zeroize();
    let Some(blob) = blob else { return Err("Store verschlüsseln fehlgeschlagen (DPAPI)".into()) };
    // Atomar: Temp-Datei + Rename, damit ein Crash den Store nicht trunkiert.
    let tmp = path.with_extension("dat.tmp");
    if let Err(e) = std::fs::write(&tmp, &blob) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Store schreiben: {e}"));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Store ersetzen: {e}")
    })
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

// --- PIN-Sperre -----------------------------------------------------------
//
// 4-stellige PIN, als PBKDF2-Hash in einer DPAPI-Datei (gebunden an das
// Windows-Konto). Die PIN ist eine Zugangs-Hürde, keine Krypto-Garantie:
// wer die DPAPI-Datei als dieser Windows-Nutzer lesen kann, kommt ohnehin
// an den Store. Vergessene PIN: pin.dat löschen setzt sie zurück.

const PIN_ITER: u32 = 100_000; // Debug-Build: PBKDF2 ist unoptimiert ~0.7 s pro Prüfung

#[derive(serde::Serialize, serde::Deserialize)]
struct PinRec {
    salt: Vec<u8>,
    hash: Vec<u8>,
    iter: u32,
}

pub fn pin_is_set(path: &Path) -> bool {
    path.exists()
}

fn pin_hash(pin: &str, salt: &[u8], iter: u32) -> Vec<u8> {
    pbkdf2_hmac_array::<Sha256, 32>(pin.as_bytes(), salt, iter).to_vec()
}

pub fn pin_set(path: &Path, pin: &str) -> Result<(), String> {
    if pin.len() != 4 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err("PIN muss aus 4 Ziffern bestehen".into());
    }
    // OS-zufälliger Salt über die SipHash-Schlüssel von RandomState (kein rand-Crate nötig).
    use std::hash::{BuildHasher, Hasher};
    let salt: Vec<u8> = (0..4)
        .flat_map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            h.finish().to_le_bytes()
        })
        .collect();
    let rec = PinRec { hash: pin_hash(pin, &salt, PIN_ITER), salt, iter: PIN_ITER };
    let mut json = serde_json::to_vec(&rec).map_err(|e| e.to_string())?;
    let blob = dpapi(&json, true).ok_or("PIN speichern: DPAPI fehlgeschlagen")?;
    json.zeroize();
    // Atomar wie der Passwort-Store.
    let tmp = path.with_extension("dat.tmp");
    std::fs::write(&tmp, &blob).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn pin_check(path: &Path, pin: &str) -> bool {
    let Some(mut plain) = std::fs::read(path).ok().and_then(|b| dpapi(&b, false)) else { return false };
    let rec = serde_json::from_slice::<PinRec>(&plain);
    plain.zeroize();
    let Ok(rec) = rec else { return false };
    let got = pin_hash(pin, &rec.salt, rec.iter);
    // XOR-Faltung statt frühem Abbruch.
    let mut diff = (got.len() ^ rec.hash.len()) as u8;
    for (x, y) in got.iter().zip(rec.hash.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// --- Chromium-Import (Chrome/Edge/Brave/Opera/Vivaldi/Chromium) ------------
//
// Windows-Schema: Local State -> os_crypt.encrypted_key (DPAPI) -> AES-256-GCM.
// Passwort-Blob: "v10"/"v11" || 12-Byte-Nonce || Ciphertext || 16-Byte-Tag.
// "v20" (App-Bound Encryption ab Chrome 127) ist ohne Browser-Prozess nicht
// entschlüsselbar -> CSV-Export anbieten.

/// Installierte Chromium-Profile-Wurzeln (User-Data-Verzeichnis je Browser).
pub fn chromium_roots() -> Vec<(&'static str, std::path::PathBuf)> {
    let mut v = vec![];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        let l = std::path::PathBuf::from(l);
        v.push(("Google Chrome", l.join("Google").join("Chrome").join("User Data")));
        v.push(("Microsoft Edge", l.join("Microsoft").join("Edge").join("User Data")));
        v.push(("Brave", l.join("BraveSoftware").join("Brave-Browser").join("User Data")));
        v.push(("Vivaldi", l.join("Vivaldi").join("User Data")));
        v.push(("Chromium", l.join("Chromium").join("User Data")));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        v.push(("Opera", std::path::PathBuf::from(a).join("Opera Software").join("Opera Stable")));
    }
    v.into_iter().filter(|(_, p)| p.is_dir()).collect()
}

/// GF(2^128)-Multiplikation für GHASH (x^128 + x^7 + x^2 + x + 1).
fn gf_mul(x: u128, y: u128) -> u128 {
    let mut z = 0u128;
    let mut v = y;
    for i in 0..128 {
        if (x >> (127 - i)) & 1 == 1 {
            z ^= v;
        }
        v = if v & 1 == 1 { (v >> 1) ^ 0xe1000000000000000000000000000000 } else { v >> 1 };
    }
    z
}

/// AES-256-GCM entschlüsseln (nur Decrypt; Tag wird geprüft).
/// `data` = Ciphertext || 16-Byte-Tag, AAD wird nicht genutzt (Chromium: keins).
fn gcm_decrypt(key: &[u8], nonce: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
    if nonce.len() != 12 || data.len() < 16 {
        return None;
    }
    let cipher = Aes256::new_from_slice(key).ok()?;
    let enc = |b: &mut [u8; 16]| {
        let mut a = Array::from(*b);
        cipher.encrypt_block(&mut a);
        *b = a.into();
    };

    let mut h = [0u8; 16];
    enc(&mut h);
    let h = u128::from_be_bytes(h);

    let (ct, tag) = data.split_at(data.len() - 16);
    let mut y = 0u128;
    for chunk in ct.chunks(16) {
        let mut block = [0u8; 16];
        block[..chunk.len()].copy_from_slice(chunk);
        y = gf_mul(y ^ u128::from_be_bytes(block), h);
    }
    // Längenblock: AAD-Bits (0) im oberen, Ciphertext-Bits im unteren 64-Bit-Teil
    y = gf_mul(y ^ (ct.len() as u128 * 8), h);

    // J0 = Nonce || 0x00000001
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;
    let mut ej0 = j0;
    enc(&mut ej0);
    let expect = y ^ u128::from_be_bytes(ej0);
    let got = u128::from_be_bytes(tag.try_into().ok()?);
    if (expect ^ got) != 0 {
        return None; // XOR-Vergleich statt frühem Abbruch
    }

    // CTR ab J0+1: Keystream-Block n = E(Nonce || n)
    let mut out = ct.to_vec();
    for (i, chunk) in out.chunks_mut(16).enumerate() {
        let mut ks = j0;
        ks[12..].copy_from_slice(&((i as u32) + 2).to_be_bytes());
        enc(&mut ks);
        for (o, k) in chunk.iter_mut().zip(ks.iter()) {
            *o ^= k;
        }
    }
    Some(out)
}

/// Alle Chromium-Logins eines Browsers (alle Profile) entschlüsseln.
pub fn import_chromium(root: &Path) -> Result<Vec<Login>, String> {
    use base64::Engine;
    // Master-Key: AES-256, selbst per DPAPI an das Windows-Konto gebunden.
    let key: Option<Vec<u8>> = std::fs::read(root.join("Local State")).ok().and_then(|raw| {
        let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
        let enc = v["os_crypt"]["encrypted_key"].as_str()?;
        let blob = base64::engine::general_purpose::STANDARD.decode(enc).ok()?;
        let blob = blob.strip_prefix(b"DPAPI")?; // 5-Byte-Marker
        dpapi(blob, false)
    });
    let mut key = key.unwrap_or_default();

    // "Login Data" liegt im Wurzelordner (Opera) oder in Default/Profile N.
    let mut dbs = vec![root.join("Login Data")];
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dbs.push(p.join("Login Data"));
            }
        }
    }
    dbs.retain(|p| p.is_file());
    if dbs.is_empty() {
        return Err("keine \"Login Data\" gefunden - Browser einmal mit gespeicherten Passwörtern gestartet?".into());
    }

    let tmp = std::env::temp_dir().join(format!("profox-chromium-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut out = vec![];
    let mut locked = 0usize;
    let mut err = None;
    for (n, db) in dbs.iter().enumerate() {
        if std::fs::metadata(db).map(|m| m.len()).unwrap_or(0) > 200 * 1024 * 1024 {
            continue;
        }
        // Kopie: Chromium hält die DB im Betrieb offen.
        let copy = tmp.join(format!("login-{n}.db"));
        if std::fs::copy(db, &copy).is_err() {
            continue;
        }
        for ext in ["-wal", "-shm"] {
            let from = db.with_file_name(format!("Login Data{ext}"));
            if from.exists() {
                let _ = std::fs::copy(&from, copy.with_file_name(format!("login-{n}.db{ext}")));
            }
        }
        let Ok(conn) = rusqlite::Connection::open(&copy) else { continue };
        let Ok(mut stmt) = conn.prepare("SELECT origin_url, username_value, password_value FROM logins") else { continue };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        }) else { continue };
        for (origin, user, enc) in rows.flatten() {
            if origin.is_empty() || enc.is_empty() {
                continue;
            }
            let pass = if enc.starts_with(b"v10") || enc.starts_with(b"v11") {
                if key.is_empty() || enc.len() < 3 + 12 + 16 {
                    locked += 1;
                    continue;
                }
                gcm_decrypt(&key, &enc[3..15], &enc[15..]).and_then(|p| String::from_utf8(p).ok())
            } else if enc.starts_with(b"v20") {
                locked += 1;
                continue;
            } else {
                // Altformat ohne Prefix: direkt DPAPI.
                dpapi(&enc, false).and_then(|p| String::from_utf8(p).ok())
            };
            match pass {
                Some(pass) if !pass.is_empty() => out.push(Login { origin, user, pass }),
                _ => { locked += 1; err = Some("Passwort nicht entschlüsselbar"); }
            }
        }
    }
    key.zeroize();
    let _ = std::fs::remove_dir_all(&tmp);
    if out.is_empty() {
        if locked > 0 {
            return Err(format!(
                "{locked} Passwörter gesperrt (Chrome 127+ \"App-Bound Encryption\") - stattdessen CSV-Export im Browser und hier importieren"
            ));
        }
        return Err(err.unwrap_or("keine Logins im Browser gespeichert").into());
    }
    Ok(out)
}

/// CSV-Import für Browser-/Manager-Exporte (Chrome, Edge, Brave, Bitwarden,
/// 1Password, KeePass ...). Spalten werden über den Header erkannt.
pub fn import_csv(text: &str) -> Result<Vec<Login>, String> {
    let rows = parse_csv(text);
    let Some(header) = rows.first() else { return Err("CSV ist leer".into()) };
    let h: Vec<String> = header.iter().map(|c| c.trim().trim_start_matches('\u{feff}').to_lowercase()).collect();
    let col = |names: &[&str]| h.iter().position(|c| names.iter().any(|n| c == n));
    let url = col(&["url", "login_uri", "uri", "website", "web site", "origin", "login_url", "hostname"]);
    let user = col(&["username", "login_username", "user", "login", "login name", "email"]);
    let pass = col(&["password", "login_password", "pass", "passwort"]);
    let typ = col(&["type"]);
    let (Some(url), Some(pass)) = (url, pass) else {
        return Err("CSV-Header ohne URL/Passwort-Spalte".into());
    };
    let mut out = vec![];
    for r in &rows[1..] {
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim()).unwrap_or("");
        if typ.map(|i| get(Some(i))).map(|t| !t.is_empty() && t != "login").unwrap_or(false) {
            continue; // Bitwarden: Notizen/Karten/Schlüssel überspringen
        }
        let mut origin = get(Some(url)).to_string();
        let pw = get(Some(pass));
        if origin.is_empty() || pw.is_empty() {
            continue;
        }
        if !origin.contains("://") {
            origin = format!("https://{origin}");
        }
        out.push(Login { origin, user: get(user).to_string(), pass: pw.to_string() });
    }
    if out.is_empty() {
        return Err("keine Login-Zeilen in der CSV gefunden".into());
    }
    Ok(out)
}

/// Minimaler RFC-4180-Parser: Anführungszeichen, doppelte Quotes, Zeilenumbrüche in Feldern.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let mut row = vec![];
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gcm_roundtrip_nist_vector() {
        // NIST GCM-Testfall (AES-256), Ciphertext/Tag mit node crypto erzeugt.
        let key = hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308");
        let nonce = hex("cafebabefacedbaddecaf888");
        let pt = hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
        let mut data = hex("522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662");
        data.extend(hex("eb9f796c8d356fc31a8433884b696f4f"));
        assert_eq!(gcm_decrypt(&key, &nonce, &data).unwrap(), pt);
        // Manipulierter Tag muss abgelehnt werden.
        let last = data.len() - 1;
        data[last] ^= 1;
        assert!(gcm_decrypt(&key, &nonce, &data).is_none());
    }

    #[test]
    fn pin_set_and_check() {
        let p = std::env::temp_dir().join(format!("profox-pin-test-{}.dat", std::process::id()));
        let _ = std::fs::remove_file(&p);
        assert!(!pin_is_set(&p));
        assert!(pin_set(&p, "12345").is_err());
        pin_set(&p, "1234").unwrap();
        assert!(pin_is_set(&p));
        assert!(pin_check(&p, "1234"));
        assert!(!pin_check(&p, "4321"));
        assert!(!pin_check(&p, ""));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn csv_detects_common_formats() {
        let chrome = "name,url,username,password\nX,https://a.de,u1,p1\n";
        let v = import_csv(chrome).unwrap();
        assert_eq!((v[0].origin.as_str(), v[0].user.as_str(), v[0].pass.as_str()), ("https://a.de", "u1", "p1"));

        let bw = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password\n\
                  ,,login,Site,\"a, b\",,0,https://b.de,u2,\"p,2\"\n\
                  ,,note,Note,,,0,,,\n";
        let v = import_csv(bw).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].origin.as_str(), v[0].user.as_str(), v[0].pass.as_str()), ("https://b.de", "u2", "p,2"));

        let no_scheme = "url,username,password\nc.de,u,p\n";
        assert_eq!(import_csv(no_scheme).unwrap()[0].origin, "https://c.de");
        assert!(import_csv("foo,bar\n1,2\n").is_err());
    }

    #[test]
    fn address_json_roundtrip() {
        let a = Address {
            first: "Ada".into(), last: "Lovelace".into(), email: "ada@example.com".into(),
            phone: "+49 123".into(), street: "Hauptstr. 1".into(), zip: "10115".into(),
            city: "Berlin".into(), country: "Deutschland".into(),
        };
        let s = serde_json::to_string(&a).unwrap();
        let back: Address = serde_json::from_str(&s).unwrap();
        assert_eq!((back.first.as_str(), back.zip.as_str(), back.city.as_str()), ("Ada", "10115", "Berlin"));
        assert!(!back.is_empty());
        assert!(Address::default().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn address_dpapi_store_roundtrip() {
        let p = std::env::temp_dir().join(format!("profox-addr-test-{}.dat", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let mut a = Address::default();
        a.city = "Hamburg".into();
        save_address(&p, &a).unwrap();
        assert_eq!(load_address(&p).unwrap().city, "Hamburg");
        let _ = std::fs::remove_file(&p);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
}
