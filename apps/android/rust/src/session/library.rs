//! Commands for the media library, and for bringing media onto the timeline.

use std::path::PathBuf;

use editor::captions::Edge;
use editor::video_track::{ClipId, LaneId, LaneKind, LaneTarget, MediaId, TrackId, VideoTrack};
use media::MediaInfo;
use serde_json::{Value, json};

use super::clips::{Place, wrong_track};
use super::command::{Answer, Command, Handled, Problem, problem, unknown};
use super::{Files, Session};

/// Where imported files go.
#[derive(Clone, Copy)]
enum Target {
    Library,
    /// The end of the main track.
    Main,
    Audio,
    At(Place),
}

impl Target {
    fn read(command: &Command) -> Result<Self, Problem> {
        if command.has("place") {
            return Ok(Self::At(command.read("place")?));
        }
        Ok(match command.optional_text("target")?.unwrap_or("main") {
            "library" => Self::Library,
            "main" => Self::Main,
            "insert" => Self::At(Place::Main),
            // On top of the others, or wherever there is room.
            "overlay" => Self::At(Place::NewLane(usize::MAX)),
            "audio" => Self::Audio,
            other => return Err(unknown("target", other)),
        })
    }
}

impl Session {
    pub(super) fn library_command(&mut self, op: &str, command: &Command, files: Files) -> Handled {
        let mut files = match files {
            Files::Media(files, failed) => Some((files, failed)),
            _ => None,
        };
        let mut file = || files.take().and_then(|(mut files, _)| files.pop());
        let answer = match op {
            "import" => {
                let Some((files, failed)) = files else { return Ok(None) };
                self.import(command, files, failed)?
            }
            "add_media" => {
                let media = self.media_of(command)?;
                self.clear_selection();
                let clip = self.place(media, Target::read(command)?, &mut command.time("at").unwrap_or(0.0))?;
                json!({ "clip": clip })
            }
            "replace_media" => {
                let id = self.clip(command)?;
                let media = match file() {
                    Some((path, info)) => self.library_item(path, info),
                    None => self.media_of(command)?,
                };
                if !self.video.replace_media(id, media) {
                    return Err(unsuitable());
                }
                json!({ "media": media })
            }
            "relink" => {
                let media = self.media_of(command)?;
                let Some((path, info)) = file() else { return Ok(None) };
                let old = self.video.asset(media).map(|asset| (asset.path.clone(), asset.info.clone()));
                let Some((old, before)) = old else { return Ok(None) };
                // Its clips would be left with nothing to show, or to play.
                if before.video.is_some() && info.video.is_none() || before.video.is_none() && !info.has_audio {
                    return Err(unsuitable());
                }
                self.missing.retain(|lost| *lost != path);
                if let Some(copied) = &mut self.clipboard {
                    copied.file_moved(&old, &path);
                }
                self.video.relink(media, path, info);
                Value::Null
            }
            "voice_over" => {
                let (at, lead) = (command.time("at")?, command.number_or("lead", 0.0)?);
                let Some((path, info)) = file() else { return Ok(None) };
                if !info.has_audio {
                    return Err(problem("no_sound", "The recording has no sound"));
                }
                self.clear_selection();
                let media = self.video.add_media(path, info);
                let clip = self.video.add_to_lane(LaneKind::Audio, media, at).ok_or_else(wrong_track)?;
                // What was said before the timeline played doesn't belong.
                self.video.trim_lane_clip(clip, Edge::Start, lead);
                self.video.move_lane_clip(clip, at);
                json!({ "media": media, "clip": clip })
            }
            "rename_media" => {
                let (media, name) = (self.media_of(command)?, command.text("name")?.trim());
                if !name.is_empty() {
                    self.change_library(|item| {
                        if item["id"] == media {
                            item["name"] = name.into();
                        }
                        true
                    })?;
                }
                Value::Null
            }
            "remove_media" => {
                let media = self.media_of(command)?;
                self.remove_media(&[media])?;
                if self.video.asset(media).is_some() {
                    return Err(problem("locked", "It is used on a locked track"));
                }
                Value::Null
            }
            "remove_unused_media" => {
                let ids = self.video.media().iter().map(|asset| asset.id);
                let unused: Vec<MediaId> = ids.filter(|id| !self.is_used(*id)).collect();
                self.remove_media(&unused)?;
                json!({ "count": unused.len() })
            }
            _ => return Ok(None),
        };
        Ok(Some(answer))
    }

    fn media_of(&self, command: &Command) -> Result<MediaId, Problem> {
        let id = command.id("media")?;
        self.video.asset(id).map(|_| id).ok_or_else(|| problem("no_media", "That file is not in the project"))
    }

    fn import(&mut self, command: &Command, files: Vec<(PathBuf, MediaInfo)>, failed: usize) -> Answer {
        let mut target = Target::read(command)?;
        let mut at = if command.has("at") { command.time("at")? } else { 0.0 };
        self.clear_selection();
        let (mut media, mut clips) = (Vec::new(), Vec::new());
        for (path, info) in files {
            let id = self.library_item(path, info);
            media.push(id);
            let Some(clip) = self.place(id, target, &mut at)? else { continue };
            clips.push(clip);
            // The next one follows on the same track.
            if let (Target::At(Place::NewLane(_)), Some(TrackId::Lane(lane))) = (target, self.video.track_of(clip)) {
                target = Target::At(Place::Lane(lane));
            }
        }
        Ok(json!({ "media": media, "clips": clips, "failed": failed }))
    }

    /// Puts media on the timeline at `at`, which moves on to its end.
    fn place(&mut self, media: MediaId, target: Target, at: &mut f64) -> Result<Option<ClipId>, Problem> {
        let info = self.video.asset(media).map(|asset| asset.info.clone());
        let Some(info) = info else { return Ok(None) };
        let picture = info.video.is_some();
        if !picture && !info.has_audio {
            return Err(unsuitable());
        }
        let clip = match target {
            Target::Library => return Ok(None),
            Target::Main | Target::At(Place::End) if picture => {
                if self.video.main_track().locked {
                    return Err(wrong_track());
                }
                self.video.append(media)
            }
            Target::At(Place::Main) if picture => self.video.insert_at(media, *at),
            Target::Audio if !info.has_audio => return Err(problem("no_sound", "That file has no sound")),
            Target::At(Place::Lane(lane)) => self.place_on(media, &info, Some(lane), LaneTarget::Lane(lane), *at),
            Target::At(Place::NewLane(index)) if picture => {
                let index = index.min(self.video.lanes().len());
                self.place_on(media, &info, None, LaneTarget::New(index), *at)
            }
            // Music never goes between the main clips.
            _ => self.video.add_to_lane(LaneKind::Audio, media, *at),
        };
        let clip = clip.ok_or_else(wrong_track)?;
        *at = self.video.clip_span(clip).map_or(*at, |(_, end)| end);
        Ok(Some(clip))
    }

    fn place_on(
        &mut self,
        media: MediaId,
        info: &MediaInfo,
        lane: Option<LaneId>,
        target: LaneTarget,
        at: f64,
    ) -> Option<ClipId> {
        let lane = match lane {
            Some(id) => Some(self.video.lanes().iter().find(|lane| lane.id == id)?),
            None => None,
        };
        if lane.is_some_and(|lane| lane.locked) {
            return None;
        }
        // A video on a sound track gives its sound.
        let kind = match lane.map(|lane| lane.kind) {
            Some(LaneKind::Audio) if info.has_audio => LaneKind::Audio,
            _ if info.video.is_some() => LaneKind::Video,
            _ => LaneKind::Audio,
        };
        let clip = self.video.add_to_lane(kind, media, at)?;
        self.video.move_to_lane(clip, target, at);
        Some(clip)
    }

    /// The library's item for a file, adding it unless it is there already.
    fn library_item(&mut self, path: PathBuf, info: MediaInfo) -> MediaId {
        let known = self.video.media().iter().find(|asset| asset.path == path && asset.info == info);
        match known.map(|asset| asset.id).filter(|_| !self.missing.contains(&path)) {
            Some(id) => id,
            None => self.video.add_media(path, info),
        }
    }

    /// Every clip and the media it is cut from.
    pub(super) fn clip_media(&self) -> impl Iterator<Item = (ClipId, MediaId)> {
        let lanes = self.video.lanes().iter().flat_map(|lane| lane.clips.iter().map(|clip| (clip.id, clip.media)));
        self.video.placed().map(|placed| (placed.clip.id, placed.clip.media)).chain(lanes)
    }

    pub(super) fn is_used(&self, media: MediaId) -> bool {
        self.clip_media().any(|(_, used)| used == media)
    }

    /// Takes media out along with its clips, but for those on locked tracks.
    fn remove_media(&mut self, media: &[MediaId]) -> Result<(), Problem> {
        let selected = self.video.selection().to_vec();
        let gone: Vec<ClipId> = self.clip_media().filter(|(_, used)| media.contains(used)).map(|(id, _)| id).collect();
        self.select_clips(&gone);
        self.video.delete_selected();
        let kept: Vec<MediaId> = media.iter().copied().filter(|id| self.is_used(*id)).collect();
        self.change_library(|item| !media.iter().any(|id| item["id"] == *id && !kept.contains(id)))?;
        let left: Vec<ClipId> = selected.into_iter().filter(|clip| !gone.contains(clip)).collect();
        self.select_clips(&left);
        Ok(())
    }

    /// Edits the media list the way the project file holds it: the engine
    /// only adds to it. `keep` may change an item, and says whether it stays.
    fn change_library(&mut self, mut keep: impl FnMut(&mut Value) -> bool) -> Result<(), Problem> {
        let selected = self.video.selection().to_vec();
        let failed = |error: serde_json::Error| problem("crashed", error.to_string());
        let mut video = serde_json::to_value(&self.video).map_err(failed)?;
        if let Some(items) = video["media"].as_array_mut() {
            items.retain_mut(|item| keep(item));
        }
        self.video = serde_json::from_value::<VideoTrack>(video).map_err(failed)?;
        self.select_clips(&selected);
        Ok(())
    }
}

fn unsuitable() -> Problem {
    problem("unsuitable_media", "That file doesn't suit this clip")
}
