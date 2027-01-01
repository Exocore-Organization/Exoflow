//! Streaming, content-defined block copies. Chunks re-synchronize after an
//! insertion. Only the offline release tool builds the base index.
use crate::{Result, require};
use std::io::{Read, Seek, SeekFrom, Write};

const MAGIC: &[u8; 8] = b"EXOPAT01";
const MAX: usize = 64 * 1024;
const LITERAL: u8 = 1;
const COPY: u8 = 2;

#[cfg(any(feature = "release-tools", test))]
pub(crate) fn generate(base: impl Read, next: impl Read, mut output: impl Write) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::io::BufReader;
    fn chunks(
        input: impl Read,
        mut visit: impl FnMut([u8; 32], &[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut chunk = Vec::with_capacity(MAX);
        let mut gear = [0_u64; 256];
        let mut seed = 1_u64;
        for item in &mut gear {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *item = seed >> 16;
        }
        let mut boundary = 0_u64;
        for byte in BufReader::with_capacity(MAX, input).bytes() {
            let b = byte?;
            chunk.push(b);
            boundary = (boundary << 1).wrapping_add(gear[b as usize]);
            if chunk.len() == MAX || (chunk.len() >= 4096 && (boundary & 0x1fff) == 0) {
                visit(Sha256::digest(&chunk).into(), &chunk)?;
                chunk.clear();
                boundary = 0;
            }
        }
        if !chunk.is_empty() {
            visit(Sha256::digest(&chunk).into(), &chunk)?;
        }
        Ok(())
    }
    let mut index = HashMap::new();
    let mut offset = 0u64;
    chunks(base, |digest, bytes| {
        index.entry(digest).or_insert(offset);
        offset += bytes.len() as u64;
        Ok(())
    })?;
    output.write_all(MAGIC)?;
    chunks(next, |digest, bytes| {
        let at = index.get(&digest);
        output.write_all(&[if at.is_some() { COPY } else { LITERAL }])?;
        output.write_all(&(bytes.len() as u32).to_le_bytes())?;
        match at {
            Some(n) => output.write_all(&n.to_le_bytes())?,
            None => output.write_all(bytes)?,
        }
        Ok(())
    })?;
    output.write_all(&[0])?;
    output.flush()?;
    Ok(())
}

pub(crate) fn reconstruct(
    mut base: impl Read + Seek,
    mut patch: impl Read,
    mut out: impl Write,
    size: u64,
    mut progress: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut data = vec![0_u8; MAX];
    let base_size = base.seek(SeekFrom::End(0))?;
    let mut written = 0u64;
    patch.read_exact(&mut data[..MAGIC.len()])?;
    require(&data[..MAGIC.len()] == MAGIC, "Unknown delta format")?;
    loop {
        patch.read_exact(&mut data[..1])?;
        let op = data[0];
        if op == 0 {
            break;
        }
        let mut word = [0; 4];
        patch.read_exact(&mut word)?;
        let length = u32::from_le_bytes(word) as usize;
        require(
            (1..=MAX).contains(&length) && length as u64 <= size - written,
            "Invalid delta length",
        )?;
        let block = &mut data[..length];
        match op {
            COPY => {
                let mut offset = [0; 8];
                patch.read_exact(&mut offset)?;
                let at = u64::from_le_bytes(offset);
                require(
                    at <= base_size && length as u64 <= base_size - at,
                    "Delta reads beyond base",
                )?;
                base.seek(SeekFrom::Start(at))?;
                base.read_exact(block)?;
            }
            LITERAL => patch.read_exact(block)?,
            _ => return Err("Invalid delta opcode".into()),
        }
        out.write_all(block)?;
        written += length as u64;
        progress(written)?;
    }
    require(
        written == size && patch.read(&mut data[..1])? == 0,
        "Wrong delta output size or trailing bytes",
    )?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn shifted_blocks_round_trip_and_trailing_or_hostile_patches_fail() {
        let source: Vec<u8> = (0..500_000).map(|n| (n % 251) as u8).collect();
        let mut target = source.clone();
        target[70000] = 5;
        let mut patch = Vec::new();
        generate(&source[..], &target[..], &mut patch).unwrap();
        assert!(patch.len() < source.len() / 2);
        let apply = |blob: &[u8]| {
            let mut got = Vec::new();
            reconstruct(
                Cursor::new(&source),
                blob,
                &mut got,
                target.len() as u64,
                |_| Ok(()),
            )?;
            Result::Ok(got)
        };
        assert_eq!(apply(&patch).unwrap(), target);
        assert!(apply(&patch[..patch.len() - 1]).is_err());
        patch.push(1);
        assert!(apply(&patch).is_err());
        for attack in [
            vec![COPY, 1, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255],
            vec![LITERAL, 255, 255, 255, 255],
            vec![9, 1, 0, 0, 0, 0],
        ] {
            assert!(apply(&[&MAGIC[..], &attack].concat()).is_err());
        }
    }
}
