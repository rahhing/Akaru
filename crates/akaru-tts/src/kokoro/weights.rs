use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use candle_core::{
    DType, Device, Tensor,
    pickle::{Object, Stack},
};
use candle_nn::VarBuilder;
use zip::ZipArchive;

use super::{Error, MAX_PHONEMES, assets::WEIGHTS};

fn parameter_name(module: &str, name: &str) -> String {
    format!("{module}.{}", name.strip_prefix("module.").unwrap_or(name))
}

pub(super) fn model(directory: &Path) -> Result<VarBuilder<'static>, Error> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(directory.join(WEIGHTS))?))?;
    let mut stack = Stack::empty();

    stack.read_loop(&mut BufReader::new(archive.by_name("model/data.pkl")?))?;

    let Object::Dict(modules) = stack.finalize()? else {
        return Err(Error::Checkpoint);
    };
    let mut tensors = HashMap::new();

    for (module, values) in modules {
        let (Object::Unicode(module), Object::Dict(parameters)) = (module, values) else {
            return Err(Error::Checkpoint);
        };
        for (name, value) in parameters {
            let Some(info) = value.into_tensor_info(name, Path::new("model/data"))? else {
                continue;
            };
            let name = parameter_name(&module, &info.name);
            let mut reader = archive.by_name_seek(&info.path)?;
            let offset = info.layout.start_offset();
            let size = info.layout.shape().elem_count() * 4;

            if info.dtype != DType::F32
                || !info.layout.is_contiguous()
                || offset.saturating_add(size) > info.storage_size * 4
            {
                return Err(Error::Parameter { name });
            }
            reader.seek(SeekFrom::Start(offset as u64))?;

            let mut bytes = vec![0; size];

            reader.read_exact(&mut bytes)?;

            let tensor =
                Tensor::from_raw_buffer(&bytes, DType::F32, info.layout.dims(), &Device::Cpu)?;

            tensors.insert(name, tensor);
        }
    }

    let normalized: Vec<_> = tensors
        .keys()
        .filter_map(|name| name.strip_suffix("_g").map(str::to_owned))
        .collect();

    for name in normalized {
        let gain = tensors
            .remove(&format!("{name}_g"))
            .ok_or(Error::Checkpoint)?;
        let direction = tensors
            .remove(&format!("{name}_v"))
            .ok_or(Error::Checkpoint)?;
        let norm = direction.sqr()?.sum_keepdim((1, 2))?.sqrt()?;

        tensors.insert(name, direction.broadcast_mul(&gain.div(&norm)?)?);
    }

    Ok(VarBuilder::from_tensors(tensors, DType::F32, &Device::Cpu))
}

pub(super) fn voice(directory: &Path, file: &str) -> Result<Tensor, Error> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(directory.join(file))?))?;

    let entry = archive
        .file_names()
        .flatten()
        .find(|name| name.ends_with("/data/0"))
        .ok_or(Error::VoiceShape)?
        .into_owned();
    let mut reader = archive.by_name(&entry)?;

    if reader.size() != (MAX_PHONEMES * 256 * 4) as u64 {
        return Err(Error::VoiceShape);
    }

    let mut bytes = Vec::with_capacity(MAX_PHONEMES * 256 * 4);

    reader.read_to_end(&mut bytes)?;
    Ok(Tensor::from_raw_buffer(
        &bytes,
        DType::F32,
        &[MAX_PHONEMES, 256],
        &Device::Cpu,
    )?)
}

#[cfg(test)]
mod tests {
    use super::parameter_name;

    #[test]
    fn checkpoint_names_keep_their_parent_module() {
        assert_eq!(
            parameter_name("decoder", "module.generator.ups.0.weight_g"),
            "decoder.generator.ups.0.weight_g"
        );
        assert_eq!(parameter_name("bert_encoder", "bias"), "bert_encoder.bias");
        assert_eq!(
            parameter_name("predictor", "module.lstm.weight_hh_l0_reverse"),
            "predictor.lstm.weight_hh_l0_reverse"
        );
    }
}
