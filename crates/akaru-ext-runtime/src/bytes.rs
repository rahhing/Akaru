use boa_engine::{
    Context, JsNativeError, JsResult, JsValue,
    object::builtins::{AlignedVec, JsArrayBuffer, JsTypedArray, JsUint8Array},
};

pub(crate) fn bytes_from_js(value: &JsValue, context: &mut Context) -> JsResult<Vec<u8>> {
    bytes_from_js_limited(value, context, usize::MAX)
}

pub(crate) fn bytes_from_js_limited(
    value: &JsValue,
    context: &mut Context,
    limit: usize,
) -> JsResult<Vec<u8>> {
    let check = |length| -> JsResult<()> {
        if length > limit {
            return Err(JsNativeError::range()
                .with_message("extension byte limit exceeded")
                .into());
        }
        Ok(())
    };

    if let Some(text) = value.as_string() {
        check(text.len())?;
        let bytes = text.to_std_string_escaped().into_bytes();
        check(bytes.len())?;
        return Ok(bytes);
    }

    let Some(object) = value.as_object() else {
        if value.is_null_or_undefined() {
            return Ok(Vec::new());
        }
        return Err(JsNativeError::typ()
            .with_message("expected bytes, an ArrayBuffer or a typed array")
            .into());
    };

    if let Ok(buffer) = JsArrayBuffer::from_object(object.clone()) {
        check(buffer.byte_length())?;
        return Ok(buffer.to_vec().unwrap_or_default());
    }

    if let Ok(typed) = JsTypedArray::from_object(object.clone()) {
        let offset = typed.byte_offset(context)?;
        let length = typed.byte_length(context)?;
        let buffer_value = typed.buffer(context)?;
        let buffer_object = buffer_value.as_object().ok_or_else(|| {
            JsNativeError::typ().with_message("typed array has no backing buffer")
        })?;
        check(length)?;
        let buffer = JsArrayBuffer::from_object(buffer_object)?;
        let Some(all) = buffer.data() else {
            return Ok(Vec::new());
        };
        let end = offset.saturating_add(length).min(all.len());
        return Ok(all.get(offset.min(end)..end).unwrap_or_default().to_vec());
    }

    if object.is_array() {
        let length = object
            .get(boa_engine::js_string!("length"), context)?
            .to_length(context)?;
        let capacity = usize::try_from(length).unwrap_or(usize::MAX);
        check(capacity)?;
        let mut collected = Vec::with_capacity(capacity);

        for index in 0..length {
            let element = object.get(index, context)?;
            let number = element.to_number(context)?;

            collected.push((number as i64 & 0xff) as u8);
        }
        return Ok(collected);
    }

    Err(JsNativeError::typ()
        .with_message("expected bytes, an ArrayBuffer or a typed array")
        .into())
}

pub(crate) fn uint8_array(bytes: &[u8], context: &mut Context) -> JsResult<JsValue> {
    let block = AlignedVec::from_slice(0, bytes);
    let buffer = JsArrayBuffer::from_byte_block(block, context)?;
    let array = JsUint8Array::from_array_buffer(buffer, context)?;
    Ok(array.into())
}
