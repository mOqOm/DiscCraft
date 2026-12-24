//! M6.1457: `disccraft-cli mcp` keeps what it learns of media files in DiscCraft's media cache, a folder of the program's
//! own outside the roots, but `disccraft_inspect`, which says it changes nothing, writes nothing to it: what its check
//! learns again of a clip that changed is known until the server ends, where the same check as a command keeps it. (A
//! test of its own, since the media cache is one for the whole program.)

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use disccraft_automation::{McpServer, PathGuard};
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::TempDir;
use disccraft_test_support::m2ts::{Pes, m2ts};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `frames` flat NTSC pictures of MPEG-2 video, in a transport stream.
fn transport_stream(frames: usize) -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![90; 720 * 480],
        cb: vec![120; 360 * 240],
        cr: vec![140; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut payload: Vec<u8> = (0..frames)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    payload.extend(encoder.finish());
    let pes = Pes {
        pid: 0x1011,
        stream_id: 0xE0,
        extension: None,
        pts: Some(90_000),
        payload,
    };
    m2ts(&[(0x1011, 0x02)], &[pes])
}

/// Every file in `dir` and what is in it.
fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else {
                files.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

/// A tool's result, which must not be an error.
fn call(server: &mut McpServer, tool: &str, arguments: Value) -> Value {
    let line = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let reply: Value =
        serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap();
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{reply}"));
    assert_eq!(reply["result"]["isError"], json!(false), "{tool}: {text}");
    serde_json::from_str(text).unwrap()
}

/// Runs `command` with `params`.
fn execute(server: &mut McpServer, command: &str, params: Value) -> Value {
    call(
        server,
        "disccraft_execute",
        json!({ "command": command, "params": params }),
    )
}

#[test]
fn inspecting_writes_nothing_to_the_media_cache() {
    let top = TempDir::new("disccraft-mcp-media-cache").unwrap();
    let (files, cache) = (top.join("files"), top.join("cache"));
    std::fs::create_dir_all(&files).unwrap();
    let clip = files.join("clip.m2ts");
    std::fs::write(&clip, transport_stream(6)).unwrap();
    // The media cache is outside the roots, as the program's own folder is.
    disccraft_engine::enable_media_cache(&cache);
    let roots = [files.clone()];
    let mut server = McpServer::new(PathGuard::new(&roots, &roots).unwrap());
    execute(
        &mut server,
        "file.new",
        json!({ "kind": "dvd", "standard": "ntsc" }),
    );
    let asset = execute(&mut server, "asset.import", json!({ "path": clip }))["asset"].clone();
    execute(&mut server, "timeline.create", json!({ "asset": asset }));
    assert!(
        contents(&cache)
            .keys()
            .any(|file| file.ends_with("media-facts.tsv")),
        "what the import learnt is kept: {:?}",
        contents(&cache).keys()
    );

    // The clip changes: the check learns it again, and keeps what it learns.
    std::fs::write(&clip, transport_stream(12)).unwrap();
    let before = contents(&cache);
    execute(&mut server, "project.check", json!({}));
    assert!(
        contents(&cache) != before,
        "the check as a command keeps what it learnt"
    );

    // It changes again: the inspection's check learns it again too, and keeps it to itself.
    std::fs::write(&clip, transport_stream(18)).unwrap();
    let before = contents(&cache);
    let inspected = call(&mut server, "disccraft_inspect", json!({}));
    assert!(inspected["check"]["errors"].is_u64(), "{inspected}");
    assert!(
        contents(&cache) == before,
        "the inspection wrote to the media cache"
    );
}
