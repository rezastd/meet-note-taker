#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use super::super::migrations::*;
    use super::super::*;
    use chrono::{Duration, Utc};

    #[test]
    fn creates_searches_and_renames_speakers() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(
                Some("Q4 Roadmap Sync".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        assert!(m.local_only);

        db.update_meeting_fields(
            &m.id,
            None,
            Some("Check GPU latency budget for whisper".into()),
            Some("## Decisions\nShip local diarization first.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        db.replace_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Speaker 1".into()),
            ],
            &[TranscriptSegment {
                id: "seg1".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_0".into(),
                start_ms: 1000,
                end_ms: 4200,
                text: "Let's finalize the WASAPI loopback buffer.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();

        // FTS5 search matches title, notes, and transcript
        assert_eq!(db.list_meetings(Some("Roadmap")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("latency")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("WASAPI")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("nonexistentxyz")).unwrap().len(), 0);

        // Speaker rename persists
        let speakers = db.rename_speaker(&m.id, "remote_0", "Elena").unwrap();
        assert_eq!(
            speakers
                .iter()
                .find(|s| s.speaker_key == "remote_0")
                .unwrap()
                .display_name,
            "Elena"
        );
    }

    #[test]
    fn seeds_builtin_templates_and_protects_from_delete() {
        let db = Database::open_in_memory().unwrap();
        let tpls = db.list_templates().unwrap();
        assert!(tpls.len() >= 5);
        assert!(db.delete_template("tpl-general").is_err());

        let custom = db
            .upsert_template(
                None,
                "Board Update".into(),
                "Concise board summary".into(),
                "List metrics and risks.".into(),
            )
            .unwrap();
        assert!(!custom.is_builtin);
        db.delete_template(&custom.id).unwrap();
    }

    #[test]
    fn recovers_interrupted_recording_and_transcribing_meetings() {
        use hound::{SampleFormat, WavSpec, WavWriter};
        use std::fs::OpenOptions;
        use std::io::{Seek, SeekFrom, Write};

        let tmp = std::env::temp_dir().join("folio_test_db_recovery");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let wav_path = tmp.join("unfinalized.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(100i16).unwrap();
                w.write_sample(-100i16).unwrap();
            }
            w.finalize().unwrap();
        }
        {
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&wav_path)
                .unwrap();
            f.seek(SeekFrom::Start(4)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::Start(40)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.flush().unwrap();
        }

        let db = Database::open_in_memory().unwrap();

        // 1. Stuck recording with unfinalized WAV -> repaired + status 'ready' + duration 2s
        let m_wav = db
            .create_meeting(
                Some("Interrupted Call".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_audio_and_status(
            &m_wav.id,
            Some(&wav_path.to_string_lossy()),
            Some(0),
            "recording",
        )
        .unwrap();

        // 2. Stuck recording with missing WAV -> cleared audio + status 'draft'
        let missing_wav = tmp.join("missing.wav");
        let m_missing = db
            .create_meeting(
                Some("Empty Recording".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_audio_and_status(
            &m_missing.id,
            Some(&missing_wav.to_string_lossy()),
            Some(0),
            "recording",
        )
        .unwrap();

        // 3. Stuck transcribing -> status 'ready'
        let m_trans = db
            .create_meeting(
                Some("Interrupted Import".into()),
                "import",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_audio_and_status(&m_trans.id, None, Some(45), "transcribing")
            .unwrap();

        let recovered = db.recover_interrupted_meetings().unwrap();
        assert_eq!(recovered.len(), 3);

        let d_wav = db.get_meeting(&m_wav.id).unwrap();
        assert_eq!(d_wav.status, "ready");
        assert_eq!(d_wav.duration_secs, 2);
        assert!(d_wav.audio_path.is_some());

        let d_missing = db.get_meeting(&m_missing.id).unwrap();
        assert_eq!(d_missing.status, "draft");
        assert!(d_missing.audio_path.is_none());

        let d_trans = db.get_meeting(&m_trans.id).unwrap();
        assert_eq!(d_trans.status, "ready");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn normalizes_lists_and_searches_tags_in_fts() {
        let db = Database::open_in_memory().unwrap();
        let m1 = db
            .create_meeting(Some("Sprint Review".into()), "live", true, None, None, None)
            .unwrap();
        let m2 = db
            .create_meeting(Some("Design Sync".into()), "live", true, None, None, None)
            .unwrap();

        let updated = db
            .update_meeting_fields(
                &m1.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(vec![
                    " #Q4-Planning ".into(),
                    "q4-planning".into(),
                    "Engineering".into(),
                    "   ".into(),
                ]),
            )
            .unwrap();
        assert_eq!(updated.tags, vec!["q4-planning", "engineering"]);

        db.update_meeting_fields(
            &m2.id,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(vec!["design".into(), "engineering".into()]),
        )
        .unwrap();

        assert_eq!(
            db.list_all_tags().unwrap(),
            vec!["design", "engineering", "q4-planning"]
        );

        let all = db.list_meetings(None).unwrap();
        assert_eq!(all.len(), 2);
        let m1_sum = all.iter().find(|m| m.id == m1.id).unwrap();
        assert_eq!(m1_sum.tags, vec!["q4-planning", "engineering"]);

        // FTS5 search matches tag
        let matched = db.list_meetings(Some("planning")).unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, m1.id);
    }

    #[test]
    fn updates_transcript_segment_and_merges_speakers() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Sync".into()), "live", true, None, None, None)
            .unwrap();

        db.replace_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Speaker 1".into()),
                ("remote_1".into(), "Speaker 2".into()),
            ],
            &[
                TranscriptSegment {
                    id: "seg1".into(),
                    meeting_id: m.id.clone(),
                    channel: "system".into(),
                    speaker_key: "remote_0".into(),
                    start_ms: 1000,
                    end_ms: 3000,
                    text: "We should use FOLA packets.".into(),
                    is_final: true,
                    pass: "final".into(),
                },
                TranscriptSegment {
                    id: "seg2".into(),
                    meeting_id: m.id.clone(),
                    channel: "system".into(),
                    speaker_key: "remote_1".into(),
                    start_ms: 4000,
                    end_ms: 6000,
                    text: "Agreed on the timeline.".into(),
                    is_final: true,
                    pass: "final".into(),
                },
            ],
        )
        .unwrap();

        // Empty text rejected
        assert!(db
            .update_transcript_segment(&m.id, "seg1", Some("   ".into()), None)
            .is_err());
        // Unknown speaker rejected
        assert!(db
            .update_transcript_segment(&m.id, "seg1", None, Some("ghost".into()))
            .is_err());

        // Add custom speaker and reassign seg1
        let custom = db.add_speaker(&m.id, "Alex").unwrap();
        let edited = db
            .update_transcript_segment(
                &m.id,
                "seg1",
                Some("We should use custom framing.".into()),
                Some(custom.speaker_key.clone()),
            )
            .unwrap();
        assert_eq!(edited.text, "We should use custom framing.");
        assert_eq!(edited.speaker_key, custom.speaker_key);

        // FTS updated with edited text
        assert_eq!(db.list_meetings(Some("framing")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("FOLA")).unwrap().len(), 0);

        // Self-merge rejected
        assert!(db
            .merge_speakers(&m.id, &custom.speaker_key, &custom.speaker_key)
            .is_err());

        // Merge remote_1 into custom speaker
        let merged = db
            .merge_speakers(&m.id, "remote_1", &custom.speaker_key)
            .unwrap();
        assert!(!merged.speakers.iter().any(|s| s.speaker_key == "remote_1"));
        assert!(merged
            .segments
            .iter()
            .all(|s| s.speaker_key == custom.speaker_key));
    }

    #[test]
    fn default_live_stt_use_local_is_false() {
        let db = Database::open_in_memory().unwrap();
        let settings = db.get_settings().unwrap();
        assert!(!settings.live_stt_use_local);
    }

    #[test]
    fn append_final_segments_preserves_prior_final_segments_and_speaker_names() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Resumed Sync".into()), "live", true, None, None, None)
            .unwrap();

        db.replace_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Remote".into()),
            ],
            &[TranscriptSegment {
                id: "seg-old".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_0".into(),
                start_ms: 1000,
                end_ms: 4000,
                text: "First session baseline.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();
        db.rename_speaker(&m.id, "remote_0", "Alice").unwrap();

        // Add temporary live segment from resumed session
        db.append_segment(&TranscriptSegment {
            id: "seg-live".into(),
            meeting_id: m.id.clone(),
            channel: "mic".into(),
            speaker_key: "you".into(),
            start_ms: 10_000,
            end_ms: 12_000,
            text: "Temporary live caption.".into(),
            is_final: false,
            pass: "live".into(),
        })
        .unwrap();

        db.append_final_segments(
            &m.id,
            &[
                ("you".into(), "You".into()),
                ("remote_0".into(), "Speaker 1".into()),
                ("remote_1".into(), "Speaker 2".into()),
            ],
            &[TranscriptSegment {
                id: "seg-new".into(),
                meeting_id: m.id.clone(),
                channel: "system".into(),
                speaker_key: "remote_1".into(),
                start_ms: 10_000,
                end_ms: 13_500,
                text: "Second session follow-up.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();

        let detail = db.get_meeting(&m.id).unwrap();
        assert_eq!(detail.segments.len(), 2);
        assert_eq!(detail.segments[0].id, "seg-old");
        assert_eq!(detail.segments[1].id, "seg-new");
        // Renamed speaker preserved; new speaker added
        assert_eq!(
            detail
                .speakers
                .iter()
                .find(|s| s.speaker_key == "remote_0")
                .unwrap()
                .display_name,
            "Alice"
        );
        assert_eq!(
            detail
                .speakers
                .iter()
                .find(|s| s.speaker_key == "remote_1")
                .unwrap()
                .display_name,
            "Speaker 2"
        );
        // FTS updated: old live text removed, new final text searchable
        assert_eq!(db.list_meetings(Some("baseline")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("Second")).unwrap().len(), 1);
        assert_eq!(db.list_meetings(Some("Temporary")).unwrap().len(), 0);
    }

    #[test]
    fn recovers_interrupted_resumed_recording_by_merging_part_wav() {
        use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
        use std::io::{Seek, SeekFrom, Write};

        let tmp = std::env::temp_dir().join("folio_test_resume_recovery");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(
                Some("Interrupted Resume".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();

        let base_wav = tmp.join(format!("{}.wav", m.id));
        let part_wav = tmp.join(format!("{}.resume-part1.wav", m.id));

        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&base_wav, spec).unwrap();
            for _ in 0..16_000 {
                w.write_sample(100i16).unwrap();
                w.write_sample(-100i16).unwrap();
            }
            w.finalize().unwrap();
        }
        {
            let mut w = WavWriter::create(&part_wav, spec).unwrap();
            for _ in 0..32_000 {
                w.write_sample(200i16).unwrap();
                w.write_sample(-200i16).unwrap();
            }
            w.finalize().unwrap();
        }
        // Corrupt part WAV header as if killed mid-recording
        {
            let mut f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&part_wav)
                .unwrap();
            f.seek(SeekFrom::Start(4)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.seek(SeekFrom::Start(40)).unwrap();
            f.write_all(&0u32.to_le_bytes()).unwrap();
            f.flush().unwrap();
        }

        db.set_meeting_audio_and_status(
            &m.id,
            Some(&base_wav.to_string_lossy()),
            Some(1),
            "recording",
        )
        .unwrap();

        let recovered = db.recover_interrupted_meetings_in(Some(&tmp)).unwrap();
        assert_eq!(recovered.len(), 1);
        assert!(!part_wav.exists());

        let detail = db.get_meeting(&m.id).unwrap();
        assert_eq!(detail.status, "ready");
        assert_eq!(detail.duration_secs, 3);
        let reader = WavReader::open(&base_wav).unwrap();
        assert_eq!(reader.duration(), 48_000);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn refreshes_default_title_timestamp_on_note_updates_only() {
        let db = Database::open_in_memory().unwrap();

        // 1. Default title refreshes on manual_notes update
        let m1 = db
            .create_meeting(
                Some("Meeting Jan 01, 00:00".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u1 = db
            .update_meeting_fields(
                &m1.id,
                None,
                Some("Updated manual note".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_ne!(u1.title, "Meeting Jan 01, 00:00");
        assert!(crate::llm::prompts::is_default_meeting_title(&u1.title));

        // 2. Default title refreshes on enhanced_notes update
        let m2 = db
            .create_meeting(
                Some("Meeting Jan 02, 01:23".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u2 = db
            .update_meeting_fields(
                &m2.id,
                None,
                None,
                Some("## Overview\nUpdated summary.".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_ne!(u2.title, "Meeting Jan 02, 01:23");
        assert!(crate::llm::prompts::is_default_meeting_title(&u2.title));

        // 3. Custom title is left untouched on manual_notes and enhanced_notes updates
        let m3 = db
            .create_meeting(
                Some("Q4 Architecture Sync".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u3 = db
            .update_meeting_fields(
                &m3.id,
                None,
                Some("Rough notes".into()),
                Some("Enhanced notes".into()),
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(u3.title, "Q4 Architecture Sync");

        // 4. Simultaneous explicit rename + manual_notes update keeps the explicit title
        let m4 = db
            .create_meeting(
                Some("Meeting Jan 03, 04:05".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u4 = db
            .update_meeting_fields(
                &m4.id,
                Some("Custom Rename".into()),
                Some("Rough notes".into()),
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(u4.title, "Custom Rename");

        // 5. Non-note update (tags only) leaves default title unchanged
        let m5 = db
            .create_meeting(
                Some("Meeting Jan 04, 06:07".into()),
                "live",
                true,
                None,
                None,
                None,
            )
            .unwrap();
        let u5 = db
            .update_meeting_fields(
                &m5.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(vec!["sync".into()]),
            )
            .unwrap();
        assert_eq!(u5.title, "Meeting Jan 04, 06:07");
    }

    #[test]
    fn sync_targets_and_states_crud_cascade_and_retry_queries() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Weekly Sync".into()), "live", false, None, None, None)
            .unwrap();

        let target = db
            .upsert_sync_target(SyncTargetInput {
                id: None,
                kind: "notion".into(),
                name: "Engineering Notes".into(),
                enabled: true,
                auto_sync: true,
                filter_tags: vec![" #Eng ".into(), "eng".into(), "Roadmap".into()],
                config: serde_json::json!({ "targetId": "1234", "targetType": "database" }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();

        assert_eq!(target.kind, "notion");
        assert_eq!(target.filter_tags, vec!["eng", "roadmap"]);
        assert!(db.list_sync_targets().unwrap().len() == 1);

        // Update existing target
        let updated_target = db
            .upsert_sync_target(SyncTargetInput {
                id: Some(target.id.clone()),
                kind: "notion".into(),
                name: "Product & Eng".into(),
                enabled: true,
                auto_sync: false,
                filter_tags: vec![],
                config: serde_json::json!({ "targetId": "1234", "targetType": "database" }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();
        assert_eq!(updated_target.name, "Product & Eng");
        assert!(!updated_target.auto_sync);
        assert!(updated_target.filter_tags.is_empty());

        // Sync state upsert & retry selection
        let past = (Utc::now() - Duration::minutes(2)).to_rfc3339();
        let future = (Utc::now() + Duration::minutes(10)).to_rfc3339();
        let now = Utc::now().to_rfc3339();

        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "syncing",
            None,
            None,
            Some("hash1"),
            None,
            None,
            0,
            None,
        )
        .unwrap();
        db.reset_interrupted_syncing_states().unwrap();
        let after_reset = db
            .get_meeting_sync_state(&m.id, &target.id)
            .unwrap()
            .unwrap();
        assert_eq!(after_reset.status, "pending");

        // Error with past retry time is due
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            Some("page-1"),
            Some("https://notion.so/page-1"),
            Some("hash1"),
            None,
            Some("timeout"),
            1,
            Some(&past),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 1);

        // Error with future retry time is not due yet
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            None,
            None,
            Some("hash1"),
            None,
            Some("timeout"),
            2,
            Some(&future),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 0);
        // Preserves prior remote_id/remote_url via COALESCE
        let preserved = db
            .get_meeting_sync_state(&m.id, &target.id)
            .unwrap()
            .unwrap();
        assert_eq!(preserved.remote_id.as_deref(), Some("page-1"));
        assert_eq!(
            preserved.remote_url.as_deref(),
            Some("https://notion.so/page-1")
        );

        // Maxed retries (>=5) excluded
        db.upsert_meeting_sync_state(
            &m.id,
            &target.id,
            "error",
            None,
            None,
            Some("hash1"),
            None,
            Some("timeout"),
            5,
            Some(&past),
        )
        .unwrap();
        assert_eq!(db.list_due_retry_sync_states(&now).unwrap().len(), 0);

        // Cascade delete on target removal
        db.delete_sync_target(&target.id).unwrap();
        assert!(db.list_meeting_sync_states(&m.id).unwrap().is_empty());
    }

    #[test]
    fn list_syncable_meetings_filters_recording_and_empty_and_clears_stale_states_on_destination_change(
    ) {
        let db = Database::open_in_memory().unwrap();

        let ready_with_notes = db
            .create_meeting(
                Some("Ready Meeting".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_audio_and_status(&ready_with_notes.id, None, Some(120), "ready")
            .unwrap();
        db.update_meeting_fields(
            &ready_with_notes.id,
            None,
            None,
            Some("## Notes\nImportant decision.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let recording_with_notes = db
            .create_meeting(Some("Live Meeting".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(&recording_with_notes.id, None, None, "recording")
            .unwrap();
        db.update_meeting_fields(
            &recording_with_notes.id,
            None,
            None,
            Some("## Live Notes\nStill talking.".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let ready_blank_notes = db
            .create_meeting(
                Some("Empty Meeting".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        db.set_meeting_audio_and_status(&ready_blank_notes.id, None, Some(10), "ready")
            .unwrap();
        db.update_meeting_fields(
            &ready_blank_notes.id,
            None,
            None,
            Some("   \n  ".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let syncable = db.list_syncable_meeting_ids().unwrap();
        assert_eq!(syncable, vec![ready_with_notes.id.clone()]);

        let target = db
            .upsert_sync_target(SyncTargetInput {
                id: None,
                kind: "notion".into(),
                name: "Initial Name".into(),
                enabled: true,
                auto_sync: true,
                filter_tags: vec![],
                config: serde_json::json!({
                    "targetId": "1234567890abcdef1234567890abcdef",
                    "targetType": "page"
                }),
                secret: None,
                clear_secret: None,
            })
            .unwrap();

        db.upsert_meeting_sync_state(
            &ready_with_notes.id,
            &target.id,
            "synced",
            Some("remote-page-1"),
            Some("https://notion.so/remote-page-1"),
            Some("hash1"),
            Some("2026-12-18T00:00:00Z"),
            None,
            0,
            None,
        )
        .unwrap();

        // Renaming / changing URL format for the same Notion UUID preserves sync states
        db.upsert_sync_target(SyncTargetInput {
            id: Some(target.id.clone()),
            kind: "notion".into(),
            name: "Renamed Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: serde_json::json!({
                "targetId": "https://www.notion.so/Team/12345678-90ab-cdef-1234-567890abcdef",
                "targetType": "page"
            }),
            secret: None,
            clear_secret: None,
        })
        .unwrap();
        assert!(db
            .get_meeting_sync_state(&ready_with_notes.id, &target.id)
            .unwrap()
            .is_some());

        // Changing targetId to a different Notion page clears stale sync states
        db.upsert_sync_target(SyncTargetInput {
            id: Some(target.id.clone()),
            kind: "notion".into(),
            name: "Renamed Notion".into(),
            enabled: true,
            auto_sync: true,
            filter_tags: vec![],
            config: serde_json::json!({
                "targetId": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "targetType": "page"
            }),
            secret: None,
            clear_secret: None,
        })
        .unwrap();
        assert!(db
            .get_meeting_sync_state(&ready_with_notes.id, &target.id)
            .unwrap()
            .is_none());
    }

    fn temp_db_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn raw_user_version(path: &Path) -> i64 {
        let conn = Connection::open(path).unwrap();
        conn.pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    fn raw_meeting_count(path: &Path) -> i64 {
        let conn = Connection::open(path).unwrap();
        conn.query_row("SELECT COUNT(*) FROM meetings", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn fresh_database_stamps_current_schema_version() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(SCHEMA_VERSION, 10);
        drop(conn);
        let meeting = db
            .create_meeting(Some("Fresh Sync".into()), "live", false, None, None, None)
            .unwrap();
        assert!(db
            .get_meeting(&meeting.id)
            .unwrap()
            .calendar_event_id
            .is_none());
    }

    #[test]
    fn legacy_database_without_user_version_is_baselined_and_preserves_rows() {
        let dir = temp_db_dir("folio_test_db_legacy");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(
                Some("Legacy Era Sync".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap()
            .id
        };
        // Simulate a true pre-migration-runner database file: no v2-v4 tables,
        // no `calendar_event_id` column, and `user_version` 0.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE action_items; DROP TABLE calendar_events; DROP TABLE chunks_fts; \
                 DROP TABLE chunks; DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 0).unwrap();
        }
        assert_eq!(raw_user_version(&path), 0);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v0").is_file());
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert!(db
            .get_meeting(&meeting_id)
            .unwrap()
            .calendar_event_id
            .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_current_database_is_idempotent() {
        let dir = temp_db_dir("folio_test_db_reopen");
        let path = dir.join("folio.db");
        let template_count = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("Stable Sync".into()), "live", false, None, None, None)
                .unwrap();
            db.list_templates().unwrap().len()
        };
        assert!(!dir.join("folio.db.pre-migration-v0").exists());
        let db = Database::open(&path).unwrap();
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert_eq!(db.list_templates().unwrap().len(), template_count);
        assert_eq!(raw_user_version(&path), SCHEMA_VERSION);
        assert!(!dir.join("folio.db.pre-migration-v0").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pre_migration_backup_snapshots_rows_and_never_overwrites() {
        let dir = temp_db_dir("folio_test_db_backup");
        let path = dir.join("folio.db");
        let db = Database::open(&path).unwrap();
        db.create_meeting(Some("Backup Sync".into()), "live", false, None, None, None)
            .unwrap();

        let dest = {
            let conn = db.writer.lock().unwrap();
            Database::backup_before_migration(db.current_path().as_deref(), &conn, 1)
                .unwrap()
                .unwrap()
        };
        assert_eq!(dest, dir.join("folio.db.pre-migration-v1"));
        assert_eq!(raw_meeting_count(&dest), 1);

        db.create_meeting(Some("Second Sync".into()), "live", false, None, None, None)
            .unwrap();
        {
            let conn = db.writer.lock().unwrap();
            Database::backup_before_migration(db.current_path().as_deref(), &conn, 1)
                .unwrap()
                .unwrap();
        }
        assert_eq!(raw_meeting_count(&dest), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_schema_version_is_rejected() {
        let dir = temp_db_dir("folio_test_db_newer");
        let path = dir.join("folio.db");
        {
            let _db = Database::open(&path).unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        assert!(Database::open(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn draft(title: &str, owner: Option<&str>) -> ActionItemDraft {
        ActionItemDraft {
            title: title.to_string(),
            owner_speaker_key: None,
            owner_name: owner.map(str::to_string),
            due_date: None,
            evidence_start_ms: Some(252_000),
        }
    }

    #[test]
    fn migrates_v1_database_to_v2_with_pre_migration_backup() {
        let dir = temp_db_dir("folio_test_db_migrate_v2");
        let path = dir.join("folio.db");
        {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V1 Era Sync".into()), "live", false, None, None, None)
                .unwrap();
        }
        // Roll the file back to a v1 shape: no action_items/calendar
        // schema at all, version 1.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE action_items; DROP TABLE calendar_events; DROP TABLE chunks_fts; \
                 DROP TABLE chunks; DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert!(dir.join("folio.db.pre-migration-v1").is_file());
        let meeting = db.list_meetings(None).unwrap()[0].clone();
        assert!(db
            .get_meeting(&meeting.id)
            .unwrap()
            .calendar_event_id
            .is_none());
        let item = db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Post-migration item".into(),
                owner_name: None,
                due_date: None,
            })
            .unwrap();
        assert_eq!(item.source, "user");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v2_database_to_v3_with_pre_migration_backup() {
        let dir = temp_db_dir("folio_test_db_migrate_v3");
        let path = dir.join("folio.db");
        {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V2 Era Sync".into()), "live", false, None, None, None)
                .unwrap();
        }
        // Roll the file back to a v2 shape: no calendar table/column, version 2.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; DROP TABLE chunks_fts; DROP TABLE chunks; \
                 DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        // v4 retrieval tables exist after migration.
        let table_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('chunks', 'chunks_fts', 'library_qa_messages')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 3);
        drop(conn);
        let meetings = db.list_meetings(None).unwrap();
        assert_eq!(meetings.len(), 1);
        assert!(db
            .get_meeting(&meetings[0].id)
            .unwrap()
            .calendar_event_id
            .is_none());
        assert!(dir.join("folio.db.pre-migration-v2").is_file());
        assert!(db
            .list_calendar_events_between("2000-01-01", "2100-01-01")
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repairs_v4_database_missing_calendar_event_id() {
        let dir = temp_db_dir("folio_test_db_repair_v4");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(
                Some("V4 Broken Sync".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap()
            .id
        };
        // Simulate a legacy DB previously stamped to v4 without `calendar_event_id`.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL).unwrap();
            conn.pragma_update(None, "user_version", 4).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v4").is_file());
        assert!(db
            .get_meeting(&meeting_id)
            .unwrap()
            .calendar_event_id
            .is_none());

        let event_id = db
            .upsert_calendar_event(&CalendarEventInput {
                title: "V4 Repair Event".into(),
                start_at: "2026-12-23T10:00:00Z".into(),
                end_at: "2026-12-23T11:00:00Z".into(),
                attendees: vec!["Alice".into()],
                location: None,
                url: None,
                source: "ics".into(),
                external_id: "repair-v4-evt-1".into(),
            })
            .unwrap();
        db.set_meeting_calendar_event(&meeting_id, Some(&event_id))
            .unwrap();
        assert_eq!(
            db.get_meeting(&meeting_id)
                .unwrap()
                .calendar_event_id
                .as_deref(),
            Some(event_id.as_str())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repairs_v3_database_missing_calendar_event_id() {
        let dir = temp_db_dir("folio_test_db_repair_v3");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(
                Some("V3 Broken Sync".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap()
            .id
        };
        // Simulate a legacy DB previously stamped to v3 without `calendar_event_id`.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE calendar_events; DROP TABLE chunks_fts; DROP TABLE chunks; \
                 DROP TABLE library_qa_messages; \
                 ALTER TABLE meetings DROP COLUMN calendar_event_id;",
            )
            .unwrap();
            conn.execute_batch(CALENDAR_EVENTS_TABLE_SQL).unwrap();
            conn.pragma_update(None, "user_version", 3).unwrap();
        }

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v3").is_file());
        assert!(db
            .get_meeting(&meeting_id)
            .unwrap()
            .calendar_event_id
            .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunks_replace_bm25_and_library_qa_round_trip() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(
                Some("Launch Review".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        db.replace_chunks(
            &meeting.id,
            &[
                ChunkDraft {
                    kind: "transcript".into(),
                    start_ms: Some(0),
                    end_ms: Some(45000),
                    text: "We will launch the pricing page on Friday".into(),
                    embedding: Some(vec![0.1, 0.2]),
                    embedding_model: Some("local:embed-multilingual-e5-small".into()),
                    embedding_dim: Some(2),
                },
                ChunkDraft {
                    kind: "notes".into(),
                    start_ms: None,
                    end_ms: None,
                    text: "Decision: hiring freeze continues".into(),
                    embedding: None,
                    embedding_model: None,
                    embedding_dim: None,
                },
            ],
        )
        .unwrap();
        let hits = db.search_chunks_bm25("\"pricing\"", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].embedding, Some(vec![0.1, 0.2]));
        assert_eq!(
            hits[0].embedding_model.as_deref(),
            Some("local:embed-multilingual-e5-small")
        );
        assert_eq!(hits[0].embedding_dim, Some(2));
        // Replace drops the old chunks entirely.
        db.replace_chunks(&meeting.id, &[]).unwrap();
        assert!(db.search_chunks_bm25("\"pricing\"", 5).unwrap().is_empty());
        assert!(db.list_all_chunks().unwrap().is_empty());

        let msg = db
            .add_library_qa_message(
                "assistant",
                "Friday launch",
                &[LibraryCitation {
                    meeting_id: meeting.id.clone(),
                    meeting_title: "Launch Review".into(),
                    start_ms: Some(0),
                    kind: "transcript".into(),
                }],
            )
            .unwrap();
        assert_eq!(msg.citations.len(), 1);
        assert_eq!(db.list_library_qa_messages().unwrap().len(), 1);
        db.clear_library_qa_messages().unwrap();
        assert!(db.list_library_qa_messages().unwrap().is_empty());
    }

    #[test]
    fn reconcile_preserves_user_edited_and_completed_items() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(
                Some("Planning Sync".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        let open = db
            .reconcile_action_items(
                &meeting.id,
                &[
                    draft("Send pricing page", Some("Elena")),
                    draft("Book venue", Some("You")),
                ],
            )
            .unwrap();
        assert_eq!(open, 2);

        let items = db.list_action_items(Some(&meeting.id), None).unwrap();
        let pricing = items
            .iter()
            .find(|i| i.title == "Send pricing page")
            .unwrap()
            .clone();
        let venue = items
            .iter()
            .find(|i| i.title == "Book venue")
            .unwrap()
            .clone();

        // User completes the pricing item and edits the venue item's title.
        db.update_action_item(
            &pricing.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();
        db.update_action_item(
            &venue.id,
            &ActionItemPatch {
                title: Some("Book the bigger venue".into()),
                owner_name: None,
                due_date: None,
                status: None,
            },
        )
        .unwrap();

        // Re-extraction: same pricing item, original venue wording, plus a new one.
        let open = db
            .reconcile_action_items(
                &meeting.id,
                &[
                    draft("Send pricing page", Some("Elena")),
                    draft("Book venue", Some("You")),
                    draft("Order lunch", None),
                ],
            )
            .unwrap();
        // The edited row keeps its fingerprint, so the re-extracted original
        // wording arrives as a new LLM row (user can delete the duplicate);
        // the completed pricing row is neither reopened nor overwritten.
        assert_eq!(open, 3);

        let items = db.list_action_items(Some(&meeting.id), None).unwrap();
        let pricing_after = items
            .iter()
            .find(|i| i.title == "Send pricing page")
            .unwrap();
        assert_eq!(pricing_after.status, "done");
        assert!(items.iter().any(|i| i.title == "Book the bigger venue"));
        assert!(items.iter().any(|i| i.title == "Book venue"));
        assert!(items.iter().any(|i| i.title == "Order lunch"));

        // A later pass that drops everything still keeps user/done rows,
        // but removes the stale open LLM row (lunch).
        let open = db.reconcile_action_items(&meeting.id, &[]).unwrap();
        assert_eq!(open, 1);
        let titles: Vec<String> = db
            .list_action_items(Some(&meeting.id), None)
            .unwrap()
            .iter()
            .map(|i| i.title.clone())
            .collect();
        assert_eq!(titles, vec!["Book the bigger venue", "Send pricing page"]);
    }

    #[test]
    fn action_item_validation_and_overdue_count() {
        let db = Database::open_in_memory().unwrap();
        let meeting = db
            .create_meeting(Some("Ops Sync".into()), "live", false, None, None, None)
            .unwrap();

        assert!(db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "   ".into(),
                owner_name: None,
                due_date: None,
            })
            .is_err());
        assert!(db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Valid title".into(),
                owner_name: None,
                due_date: Some("next Friday".into()),
            })
            .is_err());

        let yesterday = (chrono::Local::now().date_naive() - chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        let item = db
            .add_action_item(&ActionItemInput {
                meeting_id: meeting.id.clone(),
                title: "Overdue task".into(),
                owner_name: None,
                due_date: Some(yesterday),
            })
            .unwrap();
        assert_eq!(db.count_open_overdue_action_items().unwrap(), 1);

        db.update_action_item(
            &item.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();
        assert_eq!(db.count_open_overdue_action_items().unwrap(), 0);

        assert!(db
            .update_action_item(
                &item.id,
                &ActionItemPatch {
                    title: None,
                    owner_name: None,
                    due_date: Some(Some("not-a-date".into())),
                    status: None,
                },
            )
            .is_err());
        assert!(db.delete_action_item(&item.id).unwrap());
        assert!(!db.delete_action_item(&item.id).unwrap());
    }

    #[test]
    fn wal_reader_reads_concurrently_while_writer_holds_transaction() {
        let dir = temp_db_dir("folio_test_wal_pool");
        let path = dir.join("folio.db");
        let db = Database::open(&path).unwrap();
        let created = db
            .create_meeting(Some("WAL Seed".into()), "live", false, None, None, None)
            .unwrap();

        let writer_guard = db.writer.lock().unwrap();
        writer_guard.execute_batch("BEGIN IMMEDIATE;").unwrap();
        writer_guard
            .execute(
                "UPDATE meetings SET title = 'Uncommitted' WHERE id = ?1",
                params![created.id],
            )
            .unwrap();

        // Pooled read-only connection must not deadlock on writer Mutex and sees committed snapshot.
        let list = db.list_meetings(None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "WAL Seed");
        let detail = db.get_meeting(&created.id).unwrap();
        assert_eq!(detail.title, "WAL Seed");

        writer_guard.execute_batch("ROLLBACK;").unwrap();
        drop(writer_guard);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detach_clears_pooled_readers_and_reattach_reopens() {
        let dir = temp_db_dir("folio_test_detach_pool");
        let path = dir.join("folio.db");
        let db = Database::open(&path).unwrap();
        let m = db
            .create_meeting(
                Some("Before Detach".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        let _ = db.list_meetings(None).unwrap();
        assert!(!db.readers.lock().unwrap().is_empty());

        db.detach_file();
        assert!(db.readers.lock().unwrap().is_empty());
        assert!(db.current_path().is_none());

        db.reattach_file(&path).unwrap();
        assert_eq!(db.get_meeting(&m.id).unwrap().title, "Before Detach");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v5_database_to_v6_with_bookmarks_table() {
        let dir = temp_db_dir("folio_test_db_v5_v6");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V5 Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("DROP TABLE meeting_bookmarks;").unwrap();
            conn.pragma_update(None, "user_version", 5).unwrap();
        }
        assert_eq!(raw_user_version(&path), 5);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v5").is_file());

        let bm = db
            .add_bookmark(&meeting_id, 65_000, Some("Decision"))
            .unwrap();
        assert_eq!(db.list_bookmarks(&meeting_id).unwrap().len(), 1);
        assert_eq!(
            db.get_meeting(&meeting_id).unwrap().bookmarks[0].label,
            "Decision"
        );
        assert!(db.delete_bookmark(&bm.id).unwrap());
        assert!(db.list_bookmarks(&meeting_id).unwrap().is_empty());

        assert!(db
            .append_manual_note_line(&meeting_id, "- ★ [01:05] Decision")
            .unwrap());
        assert!(!db
            .append_manual_note_line(&meeting_id, "- ★ [01:05] Decision")
            .unwrap());
        assert!(db
            .get_meeting(&meeting_id)
            .unwrap()
            .manual_notes
            .contains("★ [01:05] Decision"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_action_items_with_meetings_and_due_summary() {
        let db = Database::open_in_memory().unwrap();
        let m1 = db
            .create_meeting(Some("Pricing Call".into()), "live", false, None, None, None)
            .unwrap();
        let today = "2026-12-30";
        db.add_action_item(&ActionItemInput {
            meeting_id: m1.id.clone(),
            title: "Overdue item".into(),
            owner_name: Some("Alex".into()),
            due_date: Some("2026-12-28".into()),
        })
        .unwrap();
        db.add_action_item(&ActionItemInput {
            meeting_id: m1.id.clone(),
            title: "Today item".into(),
            owner_name: None,
            due_date: Some(today.into()),
        })
        .unwrap();
        let done = db
            .add_action_item(&ActionItemInput {
                meeting_id: m1.id.clone(),
                title: "Done item".into(),
                owner_name: None,
                due_date: Some("2026-12-20".into()),
            })
            .unwrap();
        db.update_action_item(
            &done.id,
            &ActionItemPatch {
                title: None,
                owner_name: None,
                due_date: None,
                status: Some("done".into()),
            },
        )
        .unwrap();

        let (due_today, overdue) = db.count_open_due_summary(today).unwrap();
        assert_eq!(due_today, 1);
        assert_eq!(overdue, 1);

        let all = db.list_action_items_with_meetings(None).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].meeting_title, "Pricing Call");
        assert_eq!(all[0].title, "Overdue item");
        assert_eq!(
            db.list_action_items_with_meetings(Some("open"))
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn migrates_v6_database_to_v7_with_voice_profiles_and_chunk_meta() {
        let dir = temp_db_dir("folio_test_db_v6_v7");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V6 Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP TABLE voice_profiles; \
                 ALTER TABLE speakers DROP COLUMN suggested_speaker_name; \
                 ALTER TABLE speakers DROP COLUMN suggested_confidence; \
                 ALTER TABLE speakers DROP COLUMN voice_embedding; \
                 ALTER TABLE chunks DROP COLUMN embedding_model; \
                 ALTER TABLE chunks DROP COLUMN embedding_dim;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 6).unwrap();
        }
        assert_eq!(raw_user_version(&path), 6);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v6").is_file());

        db.ensure_speaker(&meeting_id, "remote_0", "Speaker 1")
            .unwrap();
        let prof = db.upsert_voice_profile("Elena", &[1.0, 0.0, 0.0]).unwrap();
        db.set_speaker_voice_metadata(
            &meeting_id,
            "remote_0",
            Some(&[0.9, 0.1, 0.0]),
            Some("Elena"),
            Some(0.64),
        )
        .unwrap();
        let detail = db.get_meeting(&meeting_id).unwrap();
        assert_eq!(
            detail.speakers[0].suggested_speaker_name.as_deref(),
            Some("Elena")
        );
        assert!(db.delete_voice_profile(&prof.id).unwrap());
        let after = db.get_meeting(&meeting_id).unwrap();
        assert!(after.speakers[0].suggested_speaker_name.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn voice_profile_centroid_averages_and_delete_all_clears_suggestions() {
        let db = Database::open_in_memory().unwrap();
        let p1 = db.upsert_voice_profile("Elena", &[1.0, 0.0, 0.0]).unwrap();
        assert_eq!(p1.sample_count, 1);
        let p2 = db.upsert_voice_profile("elena", &[0.0, 1.0, 0.0]).unwrap();
        assert_eq!(p2.id, p1.id);
        assert_eq!(p2.sample_count, 2);
        let recs = db.list_voice_profile_records().unwrap();
        assert_eq!(recs.len(), 1);
        let norm: f32 = recs[0].embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4);
        assert!((recs[0].embedding[0] - recs[0].embedding[1]).abs() < 1e-4);

        let m = db
            .create_meeting(Some("Cascade".into()), "live", true, None, None, None)
            .unwrap();
        db.ensure_speaker(&m.id, "remote_0", "Speaker 1").unwrap();
        db.set_speaker_voice_metadata(
            &m.id,
            "remote_0",
            Some(&[1.0, 0.0, 0.0]),
            Some("Elena"),
            Some(0.62),
        )
        .unwrap();
        assert_eq!(db.delete_all_voice_profiles().unwrap(), 1);
        assert!(db.list_voice_profiles().unwrap().is_empty());
        assert!(db.get_meeting(&m.id).unwrap().speakers[0]
            .suggested_speaker_name
            .is_none());
    }

    #[test]
    fn calendar_reconcile_and_delete_by_source_keep_other_sources() {
        let db = Database::open_in_memory().unwrap();
        let mk = |source: &str, ext_id: &str, start_at: &str| CalendarEventInput {
            title: format!("{source}-{ext_id}"),
            start_at: start_at.into(),
            end_at: "2026-12-31T11:00:00Z".into(),
            attendees: vec![],
            location: None,
            url: None,
            source: source.into(),
            external_id: ext_id.into(),
        };
        db.upsert_calendar_event(&mk("google", "g-keep", "2026-12-31T10:00:00Z"))
            .unwrap();
        db.upsert_calendar_event(&mk("google", "g-gone", "2026-12-31T10:00:00Z"))
            .unwrap();
        db.upsert_calendar_event(&mk("microsoft", "m-stay", "2026-12-31T10:00:00Z"))
            .unwrap();
        db.upsert_calendar_event(&mk("ics", "i-stay", "2026-12-31T10:00:00Z"))
            .unwrap();

        let removed = db
            .reconcile_calendar_events_for_source(
                "google",
                "2026-12-30T00:00:00Z",
                "2027-01-02T00:00:00Z",
                &["g-keep".to_string()],
            )
            .unwrap();
        assert_eq!(removed, 1);

        let all = db
            .list_calendar_events_between("2026-12-30T00:00:00Z", "2027-01-02T00:00:00Z")
            .unwrap();
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|e| e.external_id == "g-keep"));
        assert!(all.iter().any(|e| e.external_id == "m-stay"));
        assert!(all.iter().any(|e| e.external_id == "i-stay"));

        assert_eq!(db.delete_calendar_events_by_source("google").unwrap(), 1);
        let remaining = db
            .list_calendar_events_between("2026-12-30T00:00:00Z", "2027-01-02T00:00:00Z")
            .unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|e| e.source != "google"));
    }

    #[test]
    fn migrates_v7_to_v8_with_backup_and_new_tables() {
        let dir = temp_db_dir("folio_test_db_v7_v8");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V7 Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP INDEX IF EXISTS idx_meetings_folder; \
                 ALTER TABLE meetings DROP COLUMN folder_id; \
                 DROP TABLE IF EXISTS glossary_terms; \
                 DROP TABLE IF EXISTS folders;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 7).unwrap();
        }
        assert_eq!(raw_user_version(&path), 7);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v7").is_file());

        let folder = db
            .upsert_folder(None, "Weekly".into(), Some("#3B6E8C".into()), None)
            .unwrap();
        let updated = db
            .set_meeting_folder(&meeting_id, Some(&folder.id))
            .unwrap();
        assert_eq!(updated.folder_id.as_deref(), Some(folder.id.as_str()));
        let term = db
            .upsert_glossary_term(GlossaryTermInput {
                id: None,
                wrong_pattern: "folio lab".into(),
                replacement: "Folio Labs".into(),
                case_sensitive: Some(false),
            })
            .unwrap();
        assert_eq!(term.replacement, "Folio Labs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_crud_and_delete_sets_meeting_folder_null() {
        let db = Database::open_in_memory().unwrap();
        let f = db
            .upsert_folder(None, "Engineering".into(), Some("#1F5E4B".into()), None)
            .unwrap();
        assert_eq!(f.meeting_count, 0);
        // Case-insensitive duplicate rejected
        assert!(db
            .upsert_folder(None, "engineering".into(), None, None)
            .is_err());

        let m = db
            .create_meeting(Some("Design".into()), "live", false, None, None, None)
            .unwrap();
        db.set_meeting_folder(&m.id, Some(&f.id)).unwrap();

        let list = db.list_folders().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].meeting_count, 1);

        let renamed = db
            .upsert_folder(
                Some(f.id.clone()),
                "Platform".into(),
                Some("#8C5E3B".into()),
                Some("tpl-general".into()),
            )
            .unwrap();
        assert_eq!(renamed.name, "Platform");
        assert_eq!(renamed.meeting_count, 1);
        assert_eq!(renamed.default_template_id.as_deref(), Some("tpl-general"));

        assert!(db.delete_folder(&f.id).unwrap());
        assert!(db.list_folders().unwrap().is_empty());
        assert!(db.get_meeting(&m.id).unwrap().folder_id.is_none());
    }

    #[test]
    fn glossary_crud_word_boundary_unicode_and_apply_to_meeting() {
        let db = Database::open_in_memory().unwrap();
        let t1 = db
            .upsert_glossary_term(GlossaryTermInput {
                id: None,
                wrong_pattern: "ai".into(),
                replacement: "AI".into(),
                case_sensitive: Some(false),
            })
            .unwrap();
        let t2 = db
            .upsert_glossary_term(GlossaryTermInput {
                id: None,
                wrong_pattern: "open ai api".into(),
                replacement: "OpenAI API".into(),
                case_sensitive: Some(false),
            })
            .unwrap();
        let t3 = db
            .upsert_glossary_term(GlossaryTermInput {
                id: None,
                wrong_pattern: "Go".into(),
                replacement: "Golang".into(),
                case_sensitive: Some(true),
            })
            .unwrap();
        let t4 = db
            .upsert_glossary_term(GlossaryTermInput {
                id: None,
                wrong_pattern: "café".into(),
                replacement: "Café HQ".into(),
                case_sensitive: Some(false),
            })
            .unwrap();

        let terms = vec![t1.clone(), t2, t3, t4];
        // Longest-first, word-boundary, case-sensitive, Unicode safe (İ lowercases to 2 chars)
        let input =
            "Our daily sync uses open ai api and ai models; let's go with Go from İSTANBUL CAFÉ.";
        let replaced = apply_glossary_replacements(input, &terms);
        assert_eq!(
            replaced,
            "Our daily sync uses OpenAI API and AI models; let's go with Golang from İSTANBUL Café HQ."
        );

        // Prompt merger dedups case-insensitively and stays bounded <= 240 chars
        let merged_prompt = merge_glossary_into_prompt("Agenda, AI", &terms);
        assert!(merged_prompt.contains("OpenAI API"));
        assert!(merged_prompt.contains("Golang"));
        assert!(merged_prompt.chars().count() <= 240);
        // Should not duplicate "AI"
        assert_eq!(merged_prompt.matches("AI").count(), 2); // "AI" + "OpenAI API"

        // Apply retroactively to meeting segments
        let m = db
            .create_meeting(
                Some("Glossary Sync".into()),
                "live",
                false,
                None,
                None,
                None,
            )
            .unwrap();
        db.replace_final_segments(
            &m.id,
            &[("you".into(), "You".into())],
            &[TranscriptSegment {
                id: "s1".into(),
                meeting_id: m.id.clone(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 0,
                end_ms: 2000,
                text: "We tested open ai api in daily standup.".into(),
                is_final: true,
                pass: "final".into(),
            }],
        )
        .unwrap();
        let (updated, count) = db.apply_glossary_to_meeting(&m.id).unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            updated.segments[0].text,
            "We tested OpenAI API in daily standup."
        );

        assert!(db.delete_glossary_term(&t1.id).unwrap());
    }

    #[test]
    fn migrates_v8_to_v9_with_revisions_and_folder_default_template() {
        let dir = temp_db_dir("folio_test_db_v8_v9");
        let path = dir.join("folio.db");
        let meeting_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V8 Sync".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP INDEX IF EXISTS idx_revisions_meeting; \
                 DROP TABLE IF EXISTS meeting_note_revisions; \
                 ALTER TABLE folders DROP COLUMN default_template_id;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 8).unwrap();
        }
        assert_eq!(raw_user_version(&path), 8);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v8").is_file());

        let folder = db
            .upsert_folder(
                None,
                "Product".into(),
                Some("#1F5E4B".into()),
                Some("tpl-general".into()),
            )
            .unwrap();
        assert_eq!(folder.default_template_id.as_deref(), Some("tpl-general"));
        assert!(db.list_note_revisions(&meeting_id).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn note_revisions_dedup_cap_restore_and_folder_default_template() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .create_meeting(Some("Revisions".into()), "live", false, None, None, None)
            .unwrap();

        // Empty skipped
        assert!(db
            .save_note_revision(&m.id, "   ", "tpl-general", "enhance")
            .unwrap()
            .is_none());

        // Deduplicated when matching latest
        let r1 = db
            .save_note_revision(&m.id, "Draft v1", "tpl-general", "enhance")
            .unwrap()
            .unwrap();
        assert!(db
            .save_note_revision(&m.id, "Draft v1", "tpl-general", "enhance")
            .unwrap()
            .is_none());

        // Cap at 20 newest revisions
        for i in 2..=25 {
            db.save_note_revision(&m.id, &format!("Draft v{i}"), "tpl-general", "enhance")
                .unwrap();
        }
        let revs = db.list_note_revisions(&m.id).unwrap();
        assert_eq!(revs.len(), 20);
        assert_eq!(revs[0].content, "Draft v25");
        assert!(revs.iter().all(|r| r.id != r1.id));

        // Restore saves current notes as before_restore and updates FTS/content
        db.update_meeting_fields(
            &m.id,
            None,
            None,
            Some("Current live summary".into()),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let restored = db.restore_note_revision(&m.id, &revs[5].id).unwrap();
        assert_eq!(restored.enhanced_notes, revs[5].content);
        let after = db.list_note_revisions(&m.id).unwrap();
        assert_eq!(after.len(), 20);
        assert_eq!(after[0].source, "before_restore");
        assert_eq!(after[0].content, "Current live summary");

        // Folder default template validated against templates table
        assert!(db
            .upsert_folder(None, "Bad".into(), None, Some("missing-tpl".into()))
            .is_err());
        let custom_tpl = db
            .upsert_template(None, "Ops".into(), "Desc".into(), "Prompt".into())
            .unwrap();
        let folder = db
            .upsert_folder(None, "Ops Folder".into(), None, Some(custom_tpl.id.clone()))
            .unwrap();
        assert_eq!(
            folder.default_template_id.as_deref(),
            Some(custom_tpl.id.as_str())
        );
        // Deleting template sets default_template_id to NULL via FK
        db.delete_template(&custom_tpl.id).unwrap();
        assert!(db
            .get_folder(&folder.id)
            .unwrap()
            .unwrap()
            .default_template_id
            .is_none());
    }

    #[test]
    fn builtin_template_update_rejected_and_bookmark_label_updates() {
        let db = Database::open_in_memory().unwrap();
        assert!(db
            .upsert_template(
                Some("tpl-general".into()),
                "Hijack".into(),
                "Nope".into(),
                "Nope".into(),
            )
            .is_err());

        let m = db
            .create_meeting(Some("Bookmarks".into()), "live", false, None, None, None)
            .unwrap();
        let bm = db.add_bookmark(&m.id, 12_000, Some("Initial")).unwrap();
        let long_label = "x".repeat(220);
        let updated = db
            .update_bookmark(&bm.id, &format!("  {long_label}  "))
            .unwrap();
        assert_eq!(updated.label.chars().count(), 160);
        assert!(db.update_bookmark("missing-id", "Nope").is_err());
    }

    #[test]
    fn migrates_v9_to_v10_with_is_pinned_and_bulk_ops() {
        let dir = temp_db_dir("folio_test_db_v9_v10");
        let path = dir.join("folio.db");
        let old_id = {
            let db = Database::open(&path).unwrap();
            db.create_meeting(Some("V9 Older".into()), "live", false, None, None, None)
                .unwrap()
                .id
        };
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "DROP INDEX IF EXISTS idx_meetings_pinned; \
                 ALTER TABLE meetings DROP COLUMN is_pinned;",
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 9).unwrap();
        }
        assert_eq!(raw_user_version(&path), 9);

        let db = Database::open(&path).unwrap();
        let conn = db.writer.lock().unwrap();
        assert_eq!(Database::schema_version(&conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(SCHEMA_VERSION, 10);
        drop(conn);
        assert!(dir.join("folio.db.pre-migration-v9").is_file());

        // Existing meeting defaults to unpinned.
        assert!(!db.get_meeting(&old_id).unwrap().is_pinned);

        // Create two newer meetings; pin the oldest and confirm it sorts first.
        let m2 = db
            .create_meeting(Some("Middle".into()), "live", false, None, None, None)
            .unwrap();
        let m3 = db
            .create_meeting(Some("Newest".into()), "live", false, None, None, None)
            .unwrap();
        let pinned = db.set_meeting_pinned(&old_id, true).unwrap();
        assert!(pinned.is_pinned);

        let ordered = db.list_meetings(None).unwrap();
        assert_eq!(ordered[0].id, old_id);
        assert!(ordered[0].is_pinned);

        // Bulk move to folder (deduping IDs).
        let folder = db
            .upsert_folder(None, "Bulk Folder".into(), None, None)
            .unwrap();
        let moved = db
            .bulk_set_meetings_folder(
                &[old_id.clone(), m2.id.clone(), old_id.clone()],
                Some(&folder.id),
            )
            .unwrap();
        assert_eq!(moved, 2);
        assert_eq!(
            db.get_meeting(&old_id).unwrap().folder_id.as_deref(),
            Some(folder.id.as_str())
        );
        assert_eq!(
            db.get_meeting(&m2.id).unwrap().folder_id.as_deref(),
            Some(folder.id.as_str())
        );
        assert!(db.get_meeting(&m3.id).unwrap().folder_id.is_none());

        // Bulk add tag (dedupes and rebuilds FTS).
        let tagged = db
            .bulk_add_tag_to_meetings(&[old_id.clone(), m2.id.clone()], " Q1-Review ")
            .unwrap();
        assert_eq!(tagged, 2);
        // Re-adding same tag is idempotent.
        let tagged_again = db
            .bulk_add_tag_to_meetings(&[old_id.clone(), m2.id.clone()], "q1-review")
            .unwrap();
        assert_eq!(tagged_again, 0);
        assert!(db
            .get_meeting(&old_id)
            .unwrap()
            .tags
            .contains(&"q1-review".into()));

        // Bulk delete removes targeted rows and returns audio paths.
        db.set_meeting_audio_and_status(&m2.id, Some("/tmp/demo-m2.wav"), Some(12), "ready")
            .unwrap();
        let (deleted_count, audio_paths) = db
            .bulk_delete_meetings(&[m2.id.clone(), m3.id.clone(), m2.id.clone()])
            .unwrap();
        assert_eq!(deleted_count, 2);
        assert_eq!(audio_paths, vec!["/tmp/demo-m2.wav".to_string()]);
        assert_eq!(db.list_meetings(None).unwrap().len(), 1);
        assert_eq!(db.list_meetings(None).unwrap()[0].id, old_id);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
