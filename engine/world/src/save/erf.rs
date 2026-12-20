//! CERFFile's writing as the save path uses it: Create, SetVersion
//! ("MOD V1.0"), WriteHeader (the local time's year since 1900 and day of the year), no
//! localized strings, SetNumEntries (the key list then the resource list, sized up front), then
//! each resource appended ( / WriteResource: a GFF packed and written by
//! WriteGFFData, other files copied), its key (the name as given, its index, its type) and its
//! offset and size filled in.

const HEADER: usize = 160;
const KEY: usize = 24;
const RESOURCE: usize = 8;

/// An ERF archive of `file_type` ("MOD ") holding `entries` (name, resource type, bytes) in
/// order, its header dated `build` (year since 1900, day of the year from 0).
pub fn write_erf(file_type: &[u8; 4], entries: &[(String, u16, Vec<u8>)], build: (u32, u32)) -> Vec<u8> {
    let count = entries.len();
    let keys = HEADER;
    let resources = keys + count * KEY;
    let data = resources + count * RESOURCE;
    let mut out = Vec::with_capacity(data + entries.iter().map(|e| e.2.len()).sum::<usize>());
    out.extend(file_type);
    out.extend(b"V1.0");
    // Language count, localized string size, entry count, the strings' offset (none: where the
    // keys start), the keys', the resources', the build year and day, the description strref
    // (0); then the reserved bytes.
    for v in [0, 0, count as u32, keys as u32, keys as u32, resources as u32, build.0, build.1, 0] {
        out.extend(v.to_le_bytes());
    }
    out.resize(HEADER, 0);
    for (i, (name, restype, _)) in entries.iter().enumerate() {
        let mut key = [0u8; 16];
        for (k, b) in key.iter_mut().zip(name.bytes()) {
            *k = b;
        }
        out.extend(key);
        out.extend((i as u32).to_le_bytes());
        out.extend(restype.to_le_bytes());
        out.extend([0, 0]);
    }
    let mut offset = data;
    for (_, _, bytes) in entries {
        out.extend((offset as u32).to_le_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        offset += bytes.len();
    }
    for (_, _, bytes) in entries {
        out.extend(bytes);
    }
    out
}

/// An archive's header date: (year since 1900, day of the year).
pub fn build_date(archive: &[u8]) -> Option<(u32, u32)> {
    let word = |at: usize| archive.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    Some((word(0x20)?, word(0x24)?))
}

/// The local date as CERFFile::WriteHeader takes it (localtime's tm_year, tm_yday), from a
/// Unix time in seconds and the local time zone's offset from UTC in seconds.
pub fn date_of(unix_seconds: i64, utc_offset: i64) -> (u32, u32) {
    let days = (unix_seconds + utc_offset).div_euclid(86_400);
    // The year: from the civil date of `days` (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    ((year - 1900) as u32, (days - days_from_civil(year, 1, 1)) as u32)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let unix = days_from_civil(2026, 10, 17) * 86_400 + 3600;
        assert_eq!(date_of(unix, 0), (126, 289));
        assert_eq!(date_of(0, 0), (70, 0));
        assert_eq!(date_of(days_from_civil(2024, 12, 31) * 86_400, 0), (124, 365));
    }

    #[test]
    fn reads_back() {
        let erf = write_erf(b"MOD ", &[("101per".into(), 2023, vec![1, 2, 3]), ("Module".into(), 2014, vec![4])], (126, 289));
        let parsed = tsl_formats::erf::Erf::parse(erf.clone()).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.read(&parsed.entries[1]).unwrap(), &[4]);
        assert_eq!(build_date(&erf), Some((126, 289)));
    }
}
