use midly::MidiMessage;

use crate::model::{note_index, NoteData};

/// Parse a Standard MIDI File payload, counting `note_on` events (velocity > 0)
/// per key together with their velocity sums.
pub fn parse_midi(data: &[u8]) -> Result<NoteData, midly::Error> {
    let smf = midly::Smf::parse(data)?;
    let mut out = NoteData::new();
    for track in &smf.tracks {
        for event in track {
            if let midly::TrackEventKind::Midi {
                message: MidiMessage::NoteOn { key, vel },
                ..
            } = event.kind
            {
                let vel = vel.as_int();
                if vel > 0 {
                    if let Some(i) = note_index(key.as_int()) {
                        out.hits[i] += 1;
                        out.vel_sums[i] += vel as u32;
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::parse_midi;

    /// Build a minimal type-0 SMF from `(delta, status, d1, d2)` events.
    fn midi_file(events: &[(u32, u8, u8, u8)]) -> Vec<u8> {
        fn vlq(mut v: u32) -> Vec<u8> {
            let mut bytes = vec![(v as u8) & 0x7f];
            v >>= 7;
            while v > 0 {
                bytes.insert(0, ((v as u8) & 0x7f) | 0x80);
                v >>= 7;
            }
            bytes
        }

        let mut track = Vec::new();
        for (delta, status, d1, d2) in events {
            track.extend(vlq(*delta));
            track.push(*status);
            track.push(*d1);
            track.push(*d2);
        }
        track.extend(vlq(0));
        track.extend_from_slice(&[0xff, 0x2f, 0x00]);

        let mut out = Vec::new();
        out.extend_from_slice(b"MThd");
        out.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0]);
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(track.len() as u32).to_be_bytes());
        out.extend_from_slice(&track);
        out
    }

    fn note_on(note: u8, vel: u8) -> (u32, u8, u8, u8) {
        (0, 0x90, note, vel)
    }

    #[test]
    fn counts_notes_and_velocities() {
        let file = midi_file(&[
            note_on(60, 100),
            note_on(60, 50),
            note_on(72, 127),
            note_on(21, 1),
            note_on(108, 127),
        ]);
        let data = parse_midi(&file).unwrap();
        assert_eq!(data.total_hits(), 5);
        assert_eq!(data.hits[60 - 21], 2);
        assert_eq!(data.vel_sums[60 - 21], 150);
        assert_eq!(data.hits[72 - 21], 1);
        assert_eq!(data.hits[21 - 21], 1);
        assert_eq!(data.hits[108 - 21], 1);
    }

    #[test]
    fn ignores_note_off_and_out_of_range() {
        let file = midi_file(&[
            note_on(60, 100),
            note_on(60, 0),     // velocity 0 == note off
            (0, 0x80, 60, 0),   // explicit note off
            note_on(1, 100),    // below keyboard range
            note_on(127, 100),  // above keyboard range
            (0, 0xb0, 64, 127), // control change (ignored)
        ]);
        let data = parse_midi(&file).unwrap();
        assert_eq!(data.total_hits(), 1);
        assert_eq!(data.hits[60 - 21], 1);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_midi(b"").is_err());
        assert!(parse_midi(b"not a midi file").is_err());
    }
}
