//! The operations of the LTX API and what each one returns.

/// One kind of job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// Command name, used for default file names and job records.
    pub name: &'static str,
    /// Path segment(s) after `/v2/`. Jobs are polled at `/v2/<poll>/<id>`.
    pub poll: &'static str,
    /// Expected result keys and file extensions, to check for existing files before paying.
    pub outputs: &'static [(&'static str, &'static str)],
}

const VIDEO: &[(&str, &str)] = &[("video_url", "mp4")];

macro_rules! endpoint {
    ($id:ident, $name:literal, $poll:literal, $out:expr) => {
        pub const $id: Endpoint = Endpoint {
            name: $name,
            poll: $poll,
            outputs: $out,
        };
    };
}

endpoint!(TEXT, "text", "text-to-video", VIDEO);
endpoint!(IMAGE, "image", "image-to-video", VIDEO);
endpoint!(AUDIO, "audio", "audio-to-video", VIDEO);
endpoint!(RETAKE, "retake", "retake", VIDEO);
endpoint!(EXTEND, "extend", "extend", VIDEO);
endpoint!(REFRAME, "reframe", "video-to-video-reframe", VIDEO);
endpoint!(UPSCALE, "upscale", "video-upscale", VIDEO);
endpoint!(
    HDR,
    "hdr",
    "video-to-video-hdr",
    &[("video_url", "mp4"), ("exr_frames_url", "zip")]
);
endpoint!(
    MATTE,
    "matte",
    "video-alpha-gen",
    &[("matte_video_url", "mp4"), ("cutout_video_url", "mov")]
);
endpoint!(COMPOSITE, "composite", "video-compositing", VIDEO);
endpoint!(SHOT_EDIT, "shot-edit", "video-shot-edit", VIDEO);
endpoint!(RENDER, "render", "video-layout-to-render", VIDEO);
endpoint!(TRANSLATE, "translate", "video-translation", &[]);
endpoint!(
    TRANSLATE_PROJECT,
    "translate-project",
    "video-translation",
    &[]
);
endpoint!(
    TRANSLATE_TRANSCRIPT,
    "translate-transcript",
    "video-translation",
    &[]
);
endpoint!(
    TRANSLATE_GENERATE,
    "translate-generate",
    "video-translation",
    VIDEO
);

impl Endpoint {
    pub fn submit_path(&self) -> String {
        format!("/v2/{}", self.poll)
    }
}

/// IDs become part of a URL path, so accept only what the API uses.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
