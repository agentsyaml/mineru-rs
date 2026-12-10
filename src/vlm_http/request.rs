use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use serde_json::{Value, json};
use url::Url;

use crate::{
    SamplingParams, VlmError, VlmHttpConfig, VlmImageInput, VlmPriority, VlmRequest, VlmResult,
};

use super::errors::limit;

pub(super) fn valid_server(u: &Url) -> bool {
    matches!(u.scheme(), "http" | "https")
        && u.host_str().is_some()
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.fragment().is_none()
}
pub(super) fn model_candidates(models: &[String]) -> String {
    const MAX_BYTES: usize = 256;
    if models.is_empty() {
        return " (/v1/models returned no usable models)".into();
    }
    let mut out = " (candidates: ".to_owned();
    for (index, model) in models.iter().take(8).enumerate() {
        if index != 0 {
            out.push_str(", ");
        }
        for character in model.chars() {
            let character = if character.is_control() {
                '?'
            } else {
                character
            };
            if out.len() + character.len_utf8() + 1 >= MAX_BYTES {
                break;
            }
            out.push(character);
        }
        if out.len() + 1 >= MAX_BYTES {
            break;
        }
    }
    if models.len() > 8 && out.len() + 5 < MAX_BYTES {
        out.push_str(", ...");
    }
    out.push(')');
    out
}
fn overlay(mut a: SamplingParams, b: SamplingParams) -> SamplingParams {
    macro_rules! o {
        ($x:ident) => {
            if b.$x.is_some() {
                a.$x = b.$x
            }
        };
    }
    o!(temperature);
    o!(top_p);
    o!(top_k);
    o!(presence_penalty);
    o!(frequency_penalty);
    o!(repetition_penalty);
    o!(no_repeat_ngram_size);
    o!(max_new_tokens);
    a
}
fn put<T: serde::Serialize>(o: &mut serde_json::Map<String, Value>, k: &str, v: Option<T>) {
    if let Some(v) = v {
        o.insert(k.into(), json!(v));
    }
}
pub(super) fn build_body(
    config: &VlmHttpConfig,
    model: &str,
    prompt: Option<String>,
    sampling: Option<SamplingParams>,
    priority: VlmPriority,
    streaming: bool,
    images: Vec<(Bytes, String)>,
) -> Value {
    let images = images.into_iter().map(|(bytes, media)| {
        let mut url =
            String::with_capacity("data:;base64,".len() + media.len() + bytes.len() * 4 / 3 + 3);
        url.push_str("data:");
        url.push_str(&media);
        url.push_str(";base64,");
        STANDARD.encode_string(&bytes, &mut url);
        json!({"type":"image_url","image_url":{"url":url}})
    });
    let prompt = prompt
        .filter(|text| !text.is_empty())
        .or_else(|| config.prompt.clone())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "What is the text in the illustrate?".into());
    let mut content = Vec::new();
    if prompt.contains("<image>") {
        let mut rest = images;
        for part in prompt.splitn(rest.len() + 1, "<image>") {
            if !part.is_empty() {
                content.push(json!({"type":"text","text":part}));
            }
            if let Some(image) = rest.next() {
                content.push(image);
            }
        }
        content.extend(rest);
    } else if config.text_before_image {
        content.push(json!({"type":"text","text":prompt}));
        content.extend(images);
    } else {
        content.extend(images);
        content.push(json!({"type":"text","text":prompt}));
    }
    let mut messages = Vec::new();
    let system = config
        .system_prompt
        .clone()
        .unwrap_or_else(|| "You are a helpful assistant.".into());
    if !system.is_empty() {
        messages.push(json!({"role":"system","content":system}));
    }
    messages.push(json!({"role":"user","content":content}));
    let gpt = model.to_ascii_lowercase().starts_with("gpt");
    let mut body = json!({"model":model,"messages":messages});
    if !gpt {
        body["skip_special_tokens"] = json!(false);
    }
    if streaming {
        body["stream"] = json!(true);
    }
    let sampling = overlay(
        config.sampling_params.clone().unwrap_or_default(),
        sampling.unwrap_or_default(),
    );
    let values = body.as_object_mut().expect("json object");
    put(values, "temperature", sampling.temperature);
    put(values, "top_p", sampling.top_p);
    put(values, "presence_penalty", sampling.presence_penalty);
    put(values, "frequency_penalty", sampling.frequency_penalty);
    if !gpt {
        put(values, "top_k", sampling.top_k);
        put(values, "repetition_penalty", sampling.repetition_penalty);
    }
    if let Some(value) = sampling.no_repeat_ngram_size {
        values.insert(
            "vllm_xargs".into(),
            json!({"no_repeat_ngram_size":value,"debug":config.debug}),
        );
    }
    if let Some(value) = sampling.max_new_tokens {
        values.insert("max_completion_tokens".into(), json!(value));
        values.insert("max_tokens".into(), json!(value));
    }
    if let Some(value) = priority {
        values.insert("priority".into(), json!(value));
    }
    body
}

pub(super) fn official_body(
    config: Arc<VlmHttpConfig>,
    model: String,
    r: VlmRequest,
) -> VlmResult<Value> {
    let VlmRequest {
        images: inputs,
        prompt,
        sampling,
        priority,
    } = r;
    if inputs.len() > config.max_images_per_request {
        return Err(limit("images", config.max_images_per_request, inputs.len()));
    }
    let mut images = Vec::new();
    for image in inputs {
        match image {
            VlmImageInput::None => continue,
            VlmImageInput::Path(_) | VlmImageInput::RemoteUrl(_) => {
                return Err(VlmError::InvalidImageInput(
                    "official request requires a local image".into(),
                ));
            }
            image => {
                if let Some(image) = crate::vlm_image::admit_local_blocking(image, &config)? {
                    images.push(image);
                }
            }
        }
    }
    Ok(build_body(
        &config, &model, prompt, sampling, priority, false, images,
    ))
}
