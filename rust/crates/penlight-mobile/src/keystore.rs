//! Keeps one secret on Android. The secret lies in the app's own folder, encrypted with a key that
//! lives in the system's keystore and cannot be read out of it, not even by this app.

use crate::system::{folder, java};
use jni::objects::{JByteArray, JObject, JObjectArray, JString, JValue};
use jni::{jni_sig, jni_str, Env};
use std::path::PathBuf;

const ALIAS: &str = "penlight.key";
/// Bits of the tag that shows whether the file was tampered with.
const TAG: i32 = 128;

fn file() -> Option<PathBuf> {
    Some(folder()?.join("key.sealed"))
}

/// `Ok(None)` when nothing has been stored.
pub fn read() -> Result<Option<String>, &'static str> {
    let file = file().ok_or("no folder")?;
    let Ok(sealed) = std::fs::read(file) else { return Ok(None) };
    // One byte with the length of the nonce, the nonce, then the text.
    let (&n, rest) = sealed.split_first().ok_or("damaged file")?;
    if rest.len() <= usize::from(n) {
        return Err("damaged file");
    }
    let (nonce, text) = rest.split_at(n.into());
    let open = java(|env, _| {
        let Some(key) = key(env, false)? else { return Ok(None) };
        let nonce = env.byte_array_from_slice(nonce)?;
        let how = env.new_object(
            jni_str!("javax/crypto/spec/GCMParameterSpec"),
            jni_sig!("(I[B)V"),
            &[JValue::Int(TAG), JValue::Object(nonce.as_ref())],
        )?;
        let cipher = cipher(env)?;
        env.call_method(
            &cipher,
            jni_str!("init"),
            jni_sig!("(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V"),
            &[JValue::Int(2), JValue::Object(&key), JValue::Object(&how)],
        )?;
        finish(env, &cipher, text).map(Some)
    });
    let open = open.ok_or("the keystore refused")?.ok_or("the keystore lost its key")?;
    String::from_utf8(open).map(Some).map_err(|_| "damaged file")
}

pub fn write(secret: &str) -> Result<(), &'static str> {
    let file = file().ok_or("no folder")?;
    let sealed = java(|env, _| {
        let Some(key) = key(env, true)? else { return Ok(None) };
        let cipher = cipher(env)?;
        env.call_method(
            &cipher,
            jni_str!("init"),
            jni_sig!("(ILjava/security/Key;)V"),
            &[JValue::Int(1), JValue::Object(&key)],
        )?;
        let nonce = env.call_method(&cipher, jni_str!("getIV"), jni_sig!("()[B"), &[])?.l()?;
        let nonce = bytes(env, nonce)?;
        let mut sealed = vec![nonce.len() as u8];
        sealed.extend(nonce);
        sealed.extend(finish(env, &cipher, secret.as_bytes())?);
        Ok(Some(sealed))
    });
    let sealed = sealed.flatten().ok_or("the keystore refused")?;
    std::fs::write(file, sealed).map_err(|_| "the folder is not writable")
}

pub fn erase() {
    if let Some(f) = file() {
        let _ = std::fs::remove_file(f);
    }
    java(|env, _| {
        let store = store(env)?;
        let alias = env.new_string(ALIAS)?;
        env.call_method(
            &store,
            jni_str!("deleteEntry"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(alias.as_ref())],
        )?
        .v()
    });
}

fn bytes(env: &mut Env<'_>, o: JObject<'_>) -> jni::errors::Result<Vec<u8>> {
    let array = env.cast_local::<JByteArray>(o)?;
    env.convert_byte_array(&array)
}

fn finish(env: &mut Env<'_>, cipher: &JObject<'_>, text: &[u8]) -> jni::errors::Result<Vec<u8>> {
    let text = env.byte_array_from_slice(text)?;
    let done = env
        .call_method(cipher, jni_str!("doFinal"), jni_sig!("([B)[B"), &[JValue::Object(text.as_ref())])?
        .l()?;
    bytes(env, done)
}

fn cipher<'l>(env: &mut Env<'l>) -> jni::errors::Result<JObject<'l>> {
    let kind = env.new_string("AES/GCM/NoPadding")?;
    env.call_static_method(
        jni_str!("javax/crypto/Cipher"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;)Ljavax/crypto/Cipher;"),
        &[JValue::Object(kind.as_ref())],
    )?
    .l()
}

fn store<'l>(env: &mut Env<'l>) -> jni::errors::Result<JObject<'l>> {
    let name = env.new_string("AndroidKeyStore")?;
    let store = env
        .call_static_method(
            jni_str!("java/security/KeyStore"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
            &[JValue::Object(name.as_ref())],
        )?
        .l()?;
    env.call_method(
        &store,
        jni_str!("load"),
        jni_sig!("(Ljava/security/KeyStore$LoadStoreParameter;)V"),
        &[JValue::Object(&JObject::null())],
    )?;
    Ok(store)
}

/// The key that encrypts the secret. Made on first use if `make` is set.
fn key<'l>(env: &mut Env<'l>, make: bool) -> jni::errors::Result<Option<JObject<'l>>> {
    let store = store(env)?;
    let alias = env.new_string(ALIAS)?;
    let found = env
        .call_method(
            &store,
            jni_str!("getKey"),
            jni_sig!("(Ljava/lang/String;[C)Ljava/security/Key;"),
            &[JValue::Object(alias.as_ref()), JValue::Object(&JObject::null())],
        )?
        .l()?;
    if !found.is_null() {
        return Ok(Some(found));
    }
    if !make {
        return Ok(None);
    }
    // 3: for encrypting and decrypting.
    let plan = env.new_object(
        jni_str!("android/security/keystore/KeyGenParameterSpec$Builder"),
        jni_sig!("(Ljava/lang/String;I)V"),
        &[JValue::Object(alias.as_ref()), JValue::Int(3)],
    )?;
    for (what, value) in
        [(jni_str!("setBlockModes"), "GCM"), (jni_str!("setEncryptionPaddings"), "NoPadding")]
    {
        let value = env.new_string(value)?;
        let values = JObjectArray::<JString>::new(env, 1, &value)?;
        env.call_method(
            &plan,
            what,
            jni_sig!("([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
            &[JValue::Object(values.as_ref())],
        )?;
    }
    let plan = env
        .call_method(
            &plan,
            jni_str!("build"),
            jni_sig!("()Landroid/security/keystore/KeyGenParameterSpec;"),
            &[],
        )?
        .l()?;
    let (kind, home) = (env.new_string("AES")?, env.new_string("AndroidKeyStore")?);
    let maker = env
        .call_static_method(
            jni_str!("javax/crypto/KeyGenerator"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;"),
            &[JValue::Object(kind.as_ref()), JValue::Object(home.as_ref())],
        )?
        .l()?;
    env.call_method(
        &maker,
        jni_str!("init"),
        jni_sig!("(Ljava/security/spec/AlgorithmParameterSpec;)V"),
        &[JValue::Object(&plan)],
    )?;
    env.call_method(&maker, jni_str!("generateKey"), jni_sig!("()Ljavax/crypto/SecretKey;"), &[])?
        .l()
        .map(Some)
}
