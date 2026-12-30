use crate::{SourceView, sources::ActiveBuild};
use gpui::{AppContext, Context};
use std::io::{self, Write};

/// Only recognized media/font signatures receive a fixed, non-executable extension.
pub(super) fn kind(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"RIFF") {
        match bytes.get(8..12) {
            Some(b"WAVE") => return Some(("WAV audio", ".wav")),
            Some(b"AVI ") => return Some(("AVI video", ".avi")),
            _ => {}
        }
    }
    if bytes.starts_with(b"OggS") {
        return Some(("Ogg media", ".ogg"));
    }
    if bytes.starts_with(b"ID3")
        || bytes
            .get(..2)
            .is_some_and(|b| b[0] == 0xff && b[1] & 0xe0 == 0xe0)
    {
        return Some(("MP3 audio", ".mp3"));
    }
    if bytes.get(4..8) == Some(b"ftyp") {
        return Some(("MP4 media", ".mp4"));
    }
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some(("WebM/Matroska video", ".webm"));
    }
    if bytes.starts_with(b"OTTO") {
        return Some(("OpenType font", ".otf"));
    }
    if bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"true") {
        return Some(("TrueType font", ".ttf"));
    }
    None
}
fn prepare(bytes: &[u8]) -> io::Result<tempfile::TempPath> {
    let (_, extension) =
        kind(bytes).ok_or_else(|| io::Error::other("Unrecognized media or font signature"))?;
    let mut file = tempfile::Builder::new()
        .prefix("wow-export-preview-")
        .suffix(extension)
        .tempfile()?;
    file.write_all(bytes)?;
    file.flush()?;
    Ok(file.into_temp_path())
}
impl SourceView {
    pub(super) fn open_media(&mut self, cx: &mut Context<Self>) {
        if self.loading
            || !matches!(
                self.active_build,
                Some(ActiveBuild::Local(_) | ActiveBuild::Mpq(_))
            )
        {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        if kind(&asset.bytes).is_none() {
            return;
        }
        if self.media_temp.len() >= 16 {
            self.error = Some("Preview file limit reached. Restart the application to release temporary previews, or export RAW.".into());
            cx.notify();
            return;
        }
        let bytes = asset.bytes.clone();
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let file = prepare(&bytes)?;
                    // The user explicitly clicks Open; never execute the asset or build a shell command.
                    std::process::Command::new("explorer.exe")
                        .arg(file.as_os_str())
                        .spawn()?;
                    Ok::<_, io::Error>(file)
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(file) => {
                        view.media_temp.push(file);
                        view.export_status = Some("Requested Windows default viewer".into());
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_media_extensions_and_exact_temporary_contents() {
        let bytes = b"RIFF\x04\x00\x00\x00WAVE";
        assert_eq!(kind(bytes), Some(("WAV audio", ".wav")));
        let file = prepare(bytes).unwrap();
        assert_eq!(file.extension().unwrap(), "wav");
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert!(prepare(b"MZnot-a-viewable-file").is_err());
        assert_eq!(kind(b"OTTO"), Some(("OpenType font", ".otf")));
        assert_eq!(
            kind(b"RIFF\x04\x00\x00\x00AVI "),
            Some(("AVI video", ".avi"))
        );
        assert!(kind(b"RIFF\x04\x00\x00\x00XXXX").is_none());
    }
}
