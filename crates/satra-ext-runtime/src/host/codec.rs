use aes::{Aes128, Aes192, Aes256};
use base64::{
    Engine,
    engine::{
        DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig,
        general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    },
};
use boa_engine::{Context, JsArgs, JsNativeError, JsResult, JsString, JsValue};
use cbc::cipher::{
    BlockModeDecrypt, BlockModeEncrypt, KeyIvInit,
    block_padding::{NoPadding, Pkcs7},
};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use super::string_arg;
use crate::bytes::{bytes_from_js, uint8_array};

const LENIENT_BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);
const LENIENT_BASE64_URL: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::URL_SAFE,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

fn js_string_arg(args: &[JsValue], index: usize, context: &mut Context) -> JsResult<JsString> {
    args.get_or_undefined(index).to_string(context)
}

pub(super) fn op_utf8_encode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let text = string_arg(args, 0, context)?;
    uint8_array(text.as_bytes(), context)
}

pub(super) fn op_utf8_decode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let bytes = bytes_from_js(args.get_or_undefined(0), context)?;
    Ok(JsString::from(String::from_utf8_lossy(&bytes).as_ref()).into())
}

pub(super) fn op_latin1_encode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let text = js_string_arg(args, 0, context)?;
    let bytes: Vec<u8> = text
        .iter()
        .map(|unit| u8::try_from(unit).unwrap_or(b'?'))
        .collect();
    uint8_array(&bytes, context)
}

pub(super) fn op_latin1_decode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let bytes = bytes_from_js(args.get_or_undefined(0), context)?;
    let units: Vec<u16> = bytes.iter().map(|byte| u16::from(*byte)).collect();
    Ok(JsString::from(units.as_slice()).into())
}

pub(super) fn op_utf16_encode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let text = js_string_arg(args, 0, context)?;
    let little_endian = args.get_or_undefined(1).to_boolean();

    let bytes: Vec<u8> = text
        .iter()
        .flat_map(|unit| {
            if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            }
        })
        .collect();
    uint8_array(&bytes, context)
}

pub(super) fn op_utf16_decode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let bytes = bytes_from_js(args.get_or_undefined(0), context)?;
    let little_endian = args.get_or_undefined(1).to_boolean();

    if !bytes.len().is_multiple_of(2) {
        return Ok(JsString::default().into());
    }

    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        })
        .collect();
    Ok(JsString::from(units.as_slice()).into())
}

pub(super) fn op_base64_encode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let bytes = bytes_from_js(args.get_or_undefined(0), context)?;
    let url_safe = args.get_or_undefined(1).to_boolean();

    let encoded = if url_safe {
        URL_SAFE_NO_PAD.encode(&bytes)
    } else {
        STANDARD.encode(&bytes)
    };
    Ok(JsString::from(encoded.as_str()).into())
}

pub(super) fn op_base64_decode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let text = string_arg(args, 0, context)?;
    let lenient = args.get_or_undefined(1).to_boolean();

    let decoded = if lenient {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.contains(['-', '_']) {
            LENIENT_BASE64_URL.decode(compact.as_bytes())
        } else {
            LENIENT_BASE64.decode(compact.as_bytes())
        }
    } else {
        STANDARD.decode(text.as_bytes())
    };

    match decoded {
        Ok(bytes) => uint8_array(&bytes, context),
        Err(_) => Ok(JsValue::null()),
    }
}

pub(super) fn op_hex_encode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let bytes = bytes_from_js(args.get_or_undefined(0), context)?;
    Ok(JsString::from(hex::encode(bytes).as_str()).into())
}

pub(super) fn op_hex_decode(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let text = string_arg(args, 0, context)?;
    match hex::decode(text.trim()) {
        Ok(bytes) => uint8_array(&bytes, context),
        Err(_) => Ok(JsValue::null()),
    }
}

#[derive(Clone, Copy)]
enum CipherDirection {
    Encrypt,
    Decrypt,
}

pub(super) fn op_aes_cbc(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let direction = match string_arg(args, 0, context)?.as_str() {
        "encrypt" => CipherDirection::Encrypt,
        "decrypt" => CipherDirection::Decrypt,
        other => {
            return Err(JsNativeError::typ()
                .with_message(format!("unknown AES direction {other}"))
                .into());
        }
    };
    let key = bytes_from_js(args.get_or_undefined(1), context)?;
    let iv = bytes_from_js(args.get_or_undefined(2), context)?;
    let data = bytes_from_js(args.get_or_undefined(3), context)?;

    match aes_cbc(direction, &key, &iv, &data) {
        Some(output) => uint8_array(&output, context),
        None => Ok(JsValue::null()),
    }
}

fn aes_cbc(direction: CipherDirection, key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    match key.len() {
        16 => run_cbc::<Aes128>(direction, key, iv, data),
        24 => run_cbc::<Aes192>(direction, key, iv, data),
        32 => run_cbc::<Aes256>(direction, key, iv, data),
        _ => None,
    }
}

fn run_cbc<C>(direction: CipherDirection, key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>>
where
    C: cbc::cipher::BlockCipherEncrypt + cbc::cipher::BlockCipherDecrypt + cbc::cipher::KeyInit,
{
    match direction {
        CipherDirection::Encrypt => {
            let encryptor = cbc::Encryptor::<C>::new_from_slices(key, iv).ok()?;
            Some(encryptor.encrypt_padded_vec::<Pkcs7>(data))
        }
        CipherDirection::Decrypt => {
            if data.is_empty() || !data.len().is_multiple_of(16) {
                return None;
            }

            let decryptor = cbc::Decryptor::<C>::new_from_slices(key, iv).ok()?;
            let plain = decryptor.decrypt_padded_vec::<NoPadding>(data).ok()?;
            Some(trim_pkcs7_like_seanime(plain))
        }
    }
}

fn trim_pkcs7_like_seanime(mut plain: Vec<u8>) -> Vec<u8> {
    let Some(&last) = plain.last() else {
        return plain;
    };
    let padding = usize::from(last);

    plain.truncate(plain.len().saturating_sub(padding));
    plain
}

pub(super) fn op_digest(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let algorithm = string_arg(args, 0, context)?.to_ascii_lowercase();
    let data = bytes_from_js(args.get_or_undefined(1), context)?;

    let digest = match algorithm.as_str() {
        "md5" => Md5::digest(&data).to_vec(),
        "sha1" | "sha-1" => Sha1::digest(&data).to_vec(),
        "sha256" | "sha-256" => Sha256::digest(&data).to_vec(),
        "sha512" | "sha-512" => Sha512::digest(&data).to_vec(),
        other => {
            return Err(JsNativeError::typ()
                .with_message(format!("unsupported digest {other}"))
                .into());
        }
    };
    uint8_array(&digest, context)
}

pub(super) fn op_random_bytes(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let requested = args.get_or_undefined(0).to_length(context)?;
    let length = usize::try_from(requested.min(65_536)).unwrap_or(0);
    let mut bytes = vec![0_u8; length];

    getrandom::fill(&mut bytes)
        .map_err(|_| JsNativeError::error().with_message("system randomness unavailable"))?;
    uint8_array(&bytes, context)
}

#[cfg(test)]
mod tests {
    use super::{CipherDirection, aes_cbc, trim_pkcs7_like_seanime};

    #[test]
    fn aes_round_trip_for_every_key_size() {
        let iv = [7_u8; 16];
        let message = b"satra extension runtime";

        for key in [vec![1_u8; 16], vec![2_u8; 24], vec![3_u8; 32]] {
            let encrypted =
                aes_cbc(CipherDirection::Encrypt, &key, &iv, message).expect("encrypts");
            let decrypted =
                aes_cbc(CipherDirection::Decrypt, &key, &iv, &encrypted).expect("decrypts");

            assert_eq!(encrypted.len() % 16, 0);
            assert_eq!(decrypted, message);
        }
    }

    #[test]
    fn invalid_inputs_yield_none() {
        assert!(aes_cbc(CipherDirection::Encrypt, &[0; 5], &[0; 16], b"x").is_none());
        assert!(aes_cbc(CipherDirection::Decrypt, &[0; 16], &[0; 16], b"short").is_none());
    }

    #[test]
    fn padding_trim_matches_seanime() {
        assert_eq!(trim_pkcs7_like_seanime(vec![b'a', b'b', 2, 2]), b"ab");
        assert!(trim_pkcs7_like_seanime(vec![9, 9]).is_empty());
    }
}
