use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResult {
    pub text: String,
    pub language: String,
    pub lines: Vec<String>,
}

pub fn available_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        win::list_languages()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn recognize_png(png_bytes: &[u8], preferred_lang: Option<&str>) -> Result<OcrResult, String> {
    #[cfg(windows)]
    {
        win::recognize(png_bytes, preferred_lang)
    }
    #[cfg(not(windows))]
    {
        let _ = (png_bytes, preferred_lang);
        Err("Unsupported platform".to_string())
    }
}

#[cfg(windows)]
mod win {
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    };

    use super::OcrResult;

    pub fn list_languages() -> Vec<String> {
        let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(len) = list.Size() {
            for i in 0..len {
                if let Ok(lang) = list.GetAt(i) {
                    if let Ok(tag) = lang.LanguageTag() {
                        out.push(tag.to_string());
                    }
                }
            }
        }
        out
    }

    fn build_engine(preferred: Option<&str>) -> Result<(OcrEngine, String), String> {
        let mut try_tags: Vec<String> = Vec::new();
        if let Some(tag) = preferred {
            if !tag.trim().is_empty() {
                try_tags.push(tag.trim().to_string());
            }
        }
        for fallback in ["zh-Hans-CN", "zh-CN", "en-US"] {
            if !try_tags.iter().any(|t| t.eq_ignore_ascii_case(fallback)) {
                try_tags.push(fallback.to_string());
            }
        }

        for tag in try_tags {
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(&tag)) {
                if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                    if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                        let actual = engine
                            .RecognizerLanguage()
                            .and_then(|l| l.LanguageTag())
                            .map(|s| s.to_string())
                            .unwrap_or(tag);
                        return Ok((engine, actual));
                    }
                }
            }
        }

        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|e| format!("No Windows OCR language pack available: {}", e))?;
        let actual = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "auto".to_string());
        Ok((engine, actual))
    }

    pub fn recognize(png_bytes: &[u8], preferred_lang: Option<&str>) -> Result<OcrResult, String> {
        let (engine, language) = build_engine(preferred_lang)?;

        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| e.to_string())?;
        writer.WriteBytes(png_bytes).map_err(|e| e.to_string())?;
        writer
            .StoreAsync()
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;
        writer
            .FlushAsync()
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;
        let _ = writer.DetachStream();
        stream.Seek(0).map_err(|e| e.to_string())?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;
        let raw_bmp = decoder
            .GetSoftwareBitmapAsync()
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;
        let bmp = SoftwareBitmap::Convert(&raw_bmp, BitmapPixelFormat::Bgra8)
            .unwrap_or(raw_bmp);

        let ocr_res = engine
            .RecognizeAsync(&bmp)
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;

        let mut lines = Vec::new();
        if let Ok(line_list) = ocr_res.Lines() {
            if let Ok(len) = line_list.Size() {
                for i in 0..len {
                    if let Ok(line) = line_list.GetAt(i) {
                        if let Ok(text) = line.Text() {
                            let s = text.to_string();
                            if !s.trim().is_empty() {
                                lines.push(s);
                            }
                        }
                    }
                }
            }
        }
        let text = if lines.is_empty() {
            ocr_res.Text().map(|s| s.to_string()).unwrap_or_default()
        } else {
            lines.join("\n")
        };

        Ok(OcrResult {
            text,
            language,
            lines,
        })
    }
}
