use disccraft_project::{DiscSettings, Link, LinkStreams, SubtitleDefault, Tick};
use serde_json::Value;

/// Returns a required unsigned integer parameter.
pub(crate) fn req_u64(params: &Value, name: &str) -> Result<u64, String> {
    let value = get(params, name)?;
    as_u64(value, name)
}

/// Returns an optional unsigned integer parameter.
#[allow(dead_code)]
pub(crate) fn opt_u64(params: &Value, name: &str) -> Result<Option<u64>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(as_u64(value, name)?)),
    }
}

/// Returns a required string parameter.
pub(crate) fn req_str(params: &Value, name: &str) -> Result<String, String> {
    let value = get(params, name)?;
    value
        .as_str()
        .ok_or_else(|| format!("parameter \"{name}\" must be a string"))
        .map(str::to_string)
}

/// Returns an optional string parameter.
pub(crate) fn opt_str(params: &Value, name: &str) -> Result<Option<String>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .ok_or_else(|| format!("parameter \"{name}\" must be a string"))
            .map(|text| Some(text.to_string())),
    }
}

/// Returns an optional boolean parameter.
pub(crate) fn opt_bool(params: &Value, name: &str) -> Result<Option<bool>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| format!("parameter \"{name}\" must be true or false"))
            .map(Some),
    }
}

/// Returns a required index parameter.
pub(crate) fn req_usize(params: &Value, name: &str) -> Result<usize, String> {
    let value = req_u64(params, name)?;
    usize::try_from(value).map_err(|_| format!("parameter \"{name}\" must be a valid index"))
}

/// Returns a required link parameter.
pub(crate) fn req_link(params: &Value, name: &str) -> Result<Link, String> {
    let value = get(params, name)?;
    serde_json::from_value::<Link>(value.clone())
        .map_err(|error| format!("parameter \"{name}\" must be a valid link: {error}"))
}

/// The optional "audio" and "subtitle" parameters of a link (Encore's Specify Link: a button's, M6.118; an end
/// action's or an override's, M6.1256), each `None` when it is left out: "audio" 1 to 8 or `null` (no change),
/// "subtitle" 1 to 32, "off" or `null` (no change).
pub(crate) fn streams_params(
    params: &Value,
) -> Result<(Option<Option<u8>>, Option<SubtitleDefault>), String> {
    let audio = match params.get("audio") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=8).contains(n))
                .ok_or_else(|| "parameter \"audio\" must be 1 to 8 or null".to_string())?,
        )),
    };
    let subtitle = match params.get("subtitle") {
        None => None,
        Some(Value::Null) => Some(SubtitleDefault::NoChange),
        Some(Value::String(text)) if text == "off" => Some(SubtitleDefault::Off),
        Some(value) => Some(SubtitleDefault::Stream(
            value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=32).contains(n))
                .ok_or_else(|| {
                    "parameter \"subtitle\" must be 1 to 32, \"off\" or null".to_string()
                })?,
        )),
    };
    Ok((audio, subtitle))
}

/// `streams` with the "audio" and "subtitle" parameters that are given ([`streams_params`]).
pub(crate) fn with_streams(streams: LinkStreams, params: &Value) -> Result<LinkStreams, String> {
    let (audio, subtitle) = streams_params(params)?;
    Ok(LinkStreams {
        audio: audio.unwrap_or(streams.audio),
        subtitle: subtitle.unwrap_or(streams.subtitle),
    })
}

/// Returns a required JSON value parameter.
pub(crate) fn req_value<'a>(params: &'a Value, name: &str) -> Result<&'a Value, String> {
    get(params, name)
}

/// Returns an optional JSON value parameter.
pub(crate) fn opt_value<'a>(params: &'a Value, name: &str) -> Option<&'a Value> {
    params.get(name).filter(|value| !value.is_null())
}

/// Parses either a timecode or raw tick time parameter.
pub(crate) fn time_param(params: &Value, settings: &DiscSettings) -> Result<Tick, String> {
    time_param_at(params, settings.frame_rate())
}

/// M6.1403: [`time_param`] with a timecode counting the frames of `rate` (a timeline's own).
pub(crate) fn time_param_at(
    params: &Value,
    rate: disccraft_project::FrameRate,
) -> Result<Tick, String> {
    if let Some(value) = params.get("timecode")
        && !value.is_null()
    {
        let text = value
            .as_str()
            .ok_or_else(|| "parameter \"timecode\" must be a string".to_string())?;
        return disccraft_project::parse_time_at(text, rate)
            .map_err(|error| format!("parameter \"timecode\" is invalid: {error}"));
    }

    if let Some(value) = params.get("time")
        && !value.is_null()
    {
        let ticks = value
            .as_i64()
            .ok_or_else(|| "parameter \"time\" must be an integer".to_string())?;
        return Ok(Tick(ticks));
    }

    Err("missing parameter \"timecode\" or \"time\"".to_string())
}

fn get<'a>(params: &'a Value, name: &str) -> Result<&'a Value, String> {
    params
        .get(name)
        .ok_or_else(|| format!("missing parameter \"{name}\""))
}

fn as_u64(value: &Value, name: &str) -> Result<u64, String> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .ok_or_else(|| format!("parameter \"{name}\" must be a non-negative integer")),
        _ => Err(format!(
            "parameter \"{name}\" must be a non-negative integer"
        )),
    }
}
