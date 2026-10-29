//! Long scripts are planned natively so already-installed protocol-v1 workers
//! can generate all sections with one model load. No model/runtime update needed.
use super::*;
use std::io::{Seek, SeekFrom, Write};

const SECTION_CHARS:usize=300;
const MAX_PCM:u64=48000*2*600;

pub(super) fn sections(text:&str)->Vec<String> {
    let mut rest=text.trim(); let mut result=Vec::new();
    while rest.chars().count()>SECTION_CHARS {
        let end=rest.char_indices().nth(SECTION_CHARS).map(|(i,_)|i).unwrap();
        let prefix=&rest[..end];
        // Prefer a paragraph or sentence, then whitespace; never split UTF-8.
        let boundary=prefix.char_indices().filter_map(|(i,c)| {
            let next=i+c.len_utf8();
            ((c=='\n' || ".!?。！？".contains(c)) && next>=end/3
                && (c=='\n' || rest[next..].chars().next().is_some_and(char::is_whitespace)
                    || "。！？".contains(c))).then_some(next)
        }).last().or_else(||prefix.char_indices().filter(|(_,c)|c.is_whitespace()).map(|(i,_)|i).last())
            .filter(|i|*i>0).unwrap_or(end);
        let part=rest[..boundary].trim();if !part.is_empty(){result.push(part.to_owned());}
        rest=rest[boundary..].trim_start();
    }
    if !rest.is_empty(){result.push(rest.to_owned());} result
}

// Accept only bounded mono PCM16 at native 48kHz; do not concatenate WAV headers.
pub(super) fn pcm(path:&Path)->Result<(File,u64,u64),String> {
    let mut file=File::open(path).map_err(|_|"Cannot read a generated voice section.")?;
    let len=file.metadata().map_err(|_|"Cannot read a generated voice section.")?.len();
    let mut header=[0u8;12];file.read_exact(&mut header).map_err(|_|"Incomplete voice section.")?;
    if &header[..4]!=b"RIFF" || &header[8..]!=b"WAVE" || len>MAX_PCM+65536
        || u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64+8!=len {return Err("Invalid voice section WAV.".into());}
    let mut valid=false;let mut data=None;
    while file.stream_position().map_err(|_|"Cannot inspect voice section.")?+8<=len {
        let mut chunk=[0;8];file.read_exact(&mut chunk).map_err(|_|"Incomplete voice section.")?;
        let size=u32::from_le_bytes(chunk[4..].try_into().unwrap()) as u64;
        let offset=file.stream_position().map_err(|_|"Cannot inspect voice section.")?;
        if offset+size+(size%2)>len {return Err("Incomplete voice section.".into());}
        if &chunk[..4]==b"fmt " {
            if size<16 {return Err("Invalid voice section format.".into());}
            let mut fmt=[0;16];file.read_exact(&mut fmt).map_err(|_|"Incomplete voice section.")?;
            valid=fmt[..2]==1u16.to_le_bytes() && fmt[2..4]==1u16.to_le_bytes()
                && fmt[4..8]==48000u32.to_le_bytes() && fmt[8..12]==96000u32.to_le_bytes()
                && fmt[12..14]==2u16.to_le_bytes() && fmt[14..16]==16u16.to_le_bytes();
        } else if &chunk[..4]==b"data" {
            if data.is_some() || size<960 || size%2!=0 || size>MAX_PCM {return Err("Invalid voice section samples.".into());}
            data=Some((offset,size));
        }
        file.seek(SeekFrom::Start(offset+size+size%2)).map_err(|_|"Cannot inspect voice section.")?;
    }
    let (offset,size)=data.filter(|_|valid).ok_or("Invalid voice section format.")?;
    file.seek(SeekFrom::Start(offset)).map_err(|_|"Cannot inspect voice section.")?;
    Ok((file,offset,size))
}

pub(super) fn valid_section(path:&Path)->bool {pcm(path).is_ok()}

pub(super) fn assemble(paths:&[PathBuf],output:&Path,cancel:&AtomicBool)->Result<(),String> {
    if paths.is_empty(){return Err("No voice sections were generated.".into());}
    let mut staged=tempfile::NamedTempFile::new_in(output.parent().ok_or("Invalid voice output.")?).map_err(|_|"Cannot assemble voiceover.")?;
    let mut header=Vec::from(&b"RIFF\0\0\0\0WAVEfmt "[..]);
    header.extend(16u32.to_le_bytes());header.extend(1u16.to_le_bytes());header.extend(1u16.to_le_bytes());
    header.extend(48000u32.to_le_bytes());header.extend(96000u32.to_le_bytes());header.extend(2u16.to_le_bytes());header.extend(16u16.to_le_bytes());
    header.extend(b"data");header.extend(0u32.to_le_bytes());
    staged.write_all(&header).map_err(|_|"Cannot assemble voiceover.")?;
    let mut total=0u64; let mut buffer=[0u8;65536];
    for path in paths {
        let (mut file,_,size)=pcm(path)?;
        total=total.checked_add(size).filter(|n|*n<=MAX_PCM).ok_or("Generated voiceover exceeds the supported audio duration.")?;
        let mut remaining=size;
        while remaining>0 {
            if cancel.load(Ordering::Acquire){return Err("Voice creation canceled. No audio was added.".into());}
            let count=remaining.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..count]).map_err(|_|"Incomplete voice section.")?;
            staged.write_all(&buffer[..count]).map_err(|_|"Cannot assemble voiceover.")?;remaining-=count as u64;
        }
    }
    staged.seek(SeekFrom::Start(4)).and_then(|_|staged.write_all(&(total as u32+36).to_le_bytes()))
        .and_then(|_|staged.seek(SeekFrom::Start(40))).and_then(|_|staged.write_all(&(total as u32).to_le_bytes()))
        .and_then(|_|staged.as_file().sync_all()).map_err(|_|"Cannot finish voiceover.")?;
    if cancel.load(Ordering::Acquire){return Err("Voice creation canceled. No audio was added.".into());}
    staged.persist(output).map_err(|_|"Cannot publish the assembled voiceover.")?;Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn long_multilingual_scripts_preserve_every_word_and_bound_sections(){
        for text in [("A quiet workshop. ".repeat(100)),("你好。世界！".repeat(100)),("a".repeat(1100)),("Kumusta\n\nMonika! ".repeat(80))] {
            let parts=sections(&text);assert!(parts.len()>1);assert!(parts.iter().all(|s|s.chars().count()<=SECTION_CHARS));
            assert_eq!(parts.concat().chars().filter(|c|!c.is_whitespace()).collect::<String>(),text.chars().filter(|c|!c.is_whitespace()).collect::<String>());
        }
        assert_eq!(sections("Short story."),vec!["Short story."]);assert!(sections(" \n ").is_empty());
    }
    fn fixture(path:&Path,sample:i16) {
        let mut header=Vec::from(&b"RIFF"[..]);header.extend(996u32.to_le_bytes());header.extend(b"WAVEfmt ");header.extend(16u32.to_le_bytes());
        header.extend(1u16.to_le_bytes());header.extend(1u16.to_le_bytes());header.extend(48000u32.to_le_bytes());header.extend(96000u32.to_le_bytes());header.extend(2u16.to_le_bytes());header.extend(16u16.to_le_bytes());header.extend(b"data");header.extend(960u32.to_le_bytes());
        for _ in 0..480 {header.extend(sample.to_le_bytes());}std::fs::write(path,header).unwrap();
    }
    #[test] fn assembly_preserves_samples_and_rejects_corruption_or_cancellation(){
        let dir=tempfile::tempdir().unwrap();let a=dir.path().join("a.wav");let b=dir.path().join("b.wav");let out=dir.path().join("out.wav");
        fixture(&a,123);fixture(&b,-456);assemble(&[a.clone(),b.clone()],&out,&AtomicBool::new(false)).unwrap();
        let (mut audio,_,size)=pcm(&out).unwrap();assert_eq!(size,1920);let mut bytes=Vec::new();audio.read_to_end(&mut bytes).unwrap();
        assert!(bytes[..960].chunks_exact(2).all(|s|s==123i16.to_le_bytes()));assert!(bytes[960..].chunks_exact(2).all(|s|s==(-456i16).to_le_bytes()));
        let canceled=dir.path().join("canceled.wav");assert!(assemble(&[a.clone()],&canceled,&AtomicBool::new(true)).is_err());assert!(!canceled.exists());
        std::fs::write(&b,b"truncated").unwrap();let bad=dir.path().join("bad.wav");assert!(assemble(&[a,b],&bad,&AtomicBool::new(false)).is_err());assert!(!bad.exists());
    }
    #[test] fn invalid_rate_and_truncated_pcm_are_not_reused(){
        let temp=tempfile::tempdir().unwrap();let path=temp.path().join("section.wav");fixture(&path,100);
        let mut bytes=std::fs::read(&path).unwrap();bytes[24..28].copy_from_slice(&16000u32.to_le_bytes());std::fs::write(&path,&bytes).unwrap();
        assert!(!valid_section(&path));fixture(&path,100);
        let mut bytes=std::fs::read(&path).unwrap();bytes.truncate(bytes.len()-2);std::fs::write(&path,&bytes).unwrap();assert!(!valid_section(&path));
    }
}
