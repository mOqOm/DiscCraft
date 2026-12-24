use disccraft_project::{AssetKind, Capacity, DiscKind, Link, Project, Severity, VideoStandard};
use std::fmt::Write;

pub fn human_summary(project: &Project) -> Result<String, String> {
    let mut out = String::new();

    write_header(project, &mut out)?;
    write_assets(project, &mut out)?;
    write_timelines(project, &mut out)?;
    write_playlists(project, &mut out)?;
    write_check(project, &mut out)?;

    if out.ends_with('\n') {
        out.truncate(out.len() - 1);
    }

    Ok(out)
}

fn write_header(project: &Project, out: &mut String) -> Result<(), String> {
    writeln!(
        out,
        "Disc: {} / {} / {} ({} GiB) / regions: {}",
        kind_label(project.settings.kind),
        standard_label(project.settings.standard),
        capacity_label(project.settings.capacity),
        format_gb(project.settings.capacity.bytes()),
        regions_label(&project.settings.regions)
    )
    .map_err(|error| error.to_string())?;

    writeln!(
        out,
        "First Play: {}",
        link_label(&project.settings.first_play)
    )
    .map_err(|error| error.to_string())?;

    Ok(())
}

fn write_assets(project: &Project, out: &mut String) -> Result<(), String> {
    writeln!(out, "Assets ({})", project.assets.len()).map_err(|error| error.to_string())?;

    for asset in project.assets.values() {
        let offline = if asset.offline { " (offline)" } else { "" };
        writeln!(
            out,
            "  [{}] {} ({}) {}{}",
            asset.id.0,
            asset.name,
            asset_kind_label(asset.kind),
            asset.path,
            offline
        )
        .map_err(|error| error.to_string())?;
    }

    Ok(())
}

fn write_timelines(project: &Project, out: &mut String) -> Result<(), String> {
    writeln!(out, "Timelines ({})", project.timelines.len()).map_err(|error| error.to_string())?;

    for timeline in project.timelines.values() {
        writeln!(
            out,
            "  [{}] {}  video: [{}]  chapters: {}  end action: {}",
            timeline.id.0,
            timeline.name,
            timeline.video.0,
            timeline.chapters.len(),
            link_label(&timeline.end_action)
        )
        .map_err(|error| error.to_string())?;

        for (index, chapter) in timeline.chapters.iter().enumerate() {
            writeln!(
                out,
                "    {}  {}  {}",
                index + 1,
                // (M6.1406: in the title's frames, as the window and the commands count them.)
                disccraft_build::timeline_timecode(project, timeline.id, chapter.time),
                chapter.name
            )
            .map_err(|error| error.to_string())?;
        }
    }

    Ok(())
}

/// The playlists, each with its items as links name them (M6.1274: an item plays a timeline from a chapter or a chapter
/// playlist from an entry too).
fn write_playlists(project: &Project, out: &mut String) -> Result<(), String> {
    if project.playlists.is_empty() {
        return Ok(());
    }
    writeln!(out, "Playlists ({})", project.playlists.len()).map_err(|error| error.to_string())?;

    for playlist in project.playlists.values() {
        writeln!(
            out,
            "  [{}] {}  items: {}  end action: {}",
            playlist.id,
            playlist.name,
            playlist.items.len(),
            link_label(&playlist.end_action)
        )
        .map_err(|error| error.to_string())?;

        for (index, item) in playlist.items.iter().enumerate() {
            writeln!(out, "    {}  {}", index + 1, link_label(&item.link()))
                .map_err(|error| error.to_string())?;
        }
    }

    Ok(())
}

fn write_check(project: &Project, out: &mut String) -> Result<(), String> {
    // The whole check, as the GUI, MCP and a build run it (capacity, navigation and the media too).
    let problems = disccraft_check::check_project(project);
    let errors = problems
        .iter()
        .filter(|problem| problem.severity == Severity::Error)
        .count();
    let warnings = problems
        .iter()
        .filter(|problem| problem.severity == Severity::Warning)
        .count();

    writeln!(out, "Check: {} errors / {} warnings", errors, warnings)
        .map_err(|error| error.to_string())?;

    for problem in problems {
        writeln!(
            out,
            "  {} {}: {}",
            severity_label(problem.severity),
            problem.code,
            problem.message
        )
        .map_err(|error| error.to_string())?;
    }

    Ok(())
}

fn kind_label(kind: DiscKind) -> &'static str {
    match kind {
        DiscKind::Dvd => "DVD",
        DiscKind::BluRay => "Blu-ray",
    }
}

fn standard_label(standard: VideoStandard) -> &'static str {
    match standard {
        VideoStandard::Ntsc => "NTSC",
        VideoStandard::Pal => "PAL",
    }
}

fn capacity_label(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::Dvd5 => "DVD-5",
        Capacity::Dvd9 => "DVD-9",
        Capacity::Bd25 => "BD-25",
        Capacity::Bd50 => "BD-50",
        Capacity::Bd100 => "BD-100 (BDXL)",
        Capacity::Bd128 => "BD-128 (BDXL)",
        Capacity::Custom { bytes: _ } => "Custom",
    }
}

/// `bytes` in GiB to two places (M6.494: it was billions of bytes, named GB).
fn format_gb(bytes: u64) -> String {
    let hundredths = (u128::from(bytes) * 100 + (1 << 29)) >> 30;
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

fn regions_label(regions: &[u8]) -> String {
    if regions.is_empty() {
        return "all".to_string();
    }

    let mut out = String::new();
    for (index, region) in regions.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&region.to_string());
    }
    out
}

fn link_label(link: &Link) -> String {
    match link {
        Link::NotSet => "not set".to_string(),
        Link::Stop => "stop".to_string(),
        Link::LastMenu => "last menu".to_string(),
        Link::Resume => "resume".to_string(),
        Link::Timeline { id, chapter } => {
            format!("timeline [{}] chapter {}", id.0, chapter.saturating_add(1))
        }
        Link::Menu { id, button } => match button {
            Some(button) => format!("menu [{}] button {}", id.0, button.saturating_add(1)),
            None => format!("menu [{}]", id.0),
        },
        Link::Playlist { id } => format!("playlist [{}]", id),
        Link::ChapterPlaylist { id, entry } => match entry {
            Some(entry) => format!(
                "chapter playlist [{}] entry {}",
                id,
                entry.saturating_add(1)
            ),
            None => format!("chapter playlist [{}]", id),
        },
        Link::Slideshow { id } => format!("slideshow [{}]", id),
    }
}

fn asset_kind_label(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Video => "video",
        AssetKind::Audio => "audio",
        AssetKind::Image => "image",
        AssetKind::Subtitle => "subtitle",
        AssetKind::Other => "other",
    }
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    }
}

#[cfg(test)]
mod tests {
    use disccraft_project::{PlaylistItem, Project, Tick};
    use std::error::Error;
    use std::path::Path;

    /// M6.1274: the summary lists the playlists' items, a timeline's chapter and a chapter playlist's entry by number.
    #[test]
    fn the_summary_lists_playlist_items_from_chapters_and_entries() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("a.m2v"))?;
        let timeline = project.add_timeline(asset, None)?;
        let _ = project.add_chapter(timeline, Tick(254_016_000_000 * 10), None)?;
        let list = project.add_chapter_playlist(timeline, None)?;
        for chapter in [1, 0] {
            let _ = project.add_chapter_playlist_entry(list, chapter, None)?;
        }
        let playlist = project.add_playlist(Some("All".to_owned()))?;
        for item in [
            PlaylistItem::TimelineChapter {
                id: timeline,
                chapter: 1,
            },
            PlaylistItem::ChapterPlaylistEntry { id: list, entry: 1 },
            PlaylistItem::Timeline(timeline),
        ] {
            let _ = project.add_playlist_entry(playlist, item, None)?;
        }
        let summary = super::human_summary(&project)?;
        let t = timeline.0;
        let expected = format!(
            "Playlists (1)\n  [{playlist}] All  items: 3  end action: not set\n    1  timeline [{t}] chapter 2\n    \
             2  chapter playlist [{list}] entry 2\n    3  timeline [{t}] chapter 1\n"
        );
        assert!(summary.contains(&expected), "{summary}");
        Ok(())
    }
}
