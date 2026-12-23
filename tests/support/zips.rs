//! Zip files made here, for what is in them (W3.4).

/// A zip with these files in it, unpacked.
pub fn zip(files: &[(&str, impl AsRef<[u8]>)]) -> Vec<u8> {
    let (mut zip, mut list) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let content = content.as_ref();
        let sizes = u32::try_from(content.len()).expect("small").to_le_bytes();
        let length = u16::try_from(name.len()).expect("short").to_le_bytes();
        let at = u32::try_from(zip.len()).expect("small").to_le_bytes();
        // No checksum: nobody here reads it.
        let common = [&[0; 10][..], &sizes, &sizes, &length, &[0; 2]].concat();
        list.extend([b"PK\x01\x02\x14\0\x14\0\0\0", &common[..]].concat());
        list.extend([&[0; 10][..], &at, name.as_bytes()].concat());
        zip.extend([b"PK\x03\x04\x14\0\0\0", &common[..]].concat());
        zip.extend([name.as_bytes(), content].concat());
    }
    let count = u16::try_from(files.len()).expect("few").to_le_bytes();
    let length = u32::try_from(list.len()).expect("small").to_le_bytes();
    let start = u32::try_from(zip.len()).expect("small").to_le_bytes();
    zip.extend(list);
    zip.extend(
        [
            b"PK\x05\x06\0\0\0\0",
            &count[..],
            &count,
            &length,
            &start,
            &[0; 2],
        ]
        .concat(),
    );
    zip
}
