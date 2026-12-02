// Shared by the fuzz targets. An input is a file name's extension, a NUL,
// then the file's bytes ("gp5\0FICHIER GUITAR PRO v5.00..."), so the
// fuzzer can change what a file is named as well as what is in it. An
// input with no NUL is read as a Guitar Pro 5 file.

pub fn split(input: &[u8]) -> (String, &[u8]) {
    match input.iter().take(12).position(|&b| b == 0) {
        Some(i) => (
            format!("fuzz.{}", String::from_utf8_lossy(&input[..i])),
            &input[i + 1..],
        ),
        None => ("fuzz.gp5".into(), input),
    }
}
