//! 本地音乐扫描探针：扫描指定目录并输出曲目/封面/错误，可选验证单个文件读取。
//! 运行：`cargo run --example local_scan_probe -- <music_dir> <covers_dir>`

use std::path::PathBuf;

use netease_linux_lib::local_music::{read_files, scan_dirs};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("usage: local_scan_probe <music_dir> <covers_dir>");
    let covers = PathBuf::from(args.next().expect("usage: local_scan_probe <music_dir> <covers_dir>"));
    let result = scan_dirs(&[dir], &covers);
    println!("tracks={} errors={}", result.tracks.len(), result.errors.len());
    for track in &result.tracks {
        println!(
            "  id={} title={:?} artist={:?} album={:?} duration_ms={} file={} cover={:?}",
            track.id, track.title, track.artist, track.album, track.duration_ms, track.file_name, track.cover_path
        );
    }
    for err in &result.errors {
        println!("  error: {err}");
    }
    if let Some(first) = result.tracks.first() {
        let single = read_files(&[first.path.clone()], &covers).expect("read_files");
        println!("single read_files => {} track, title={:?}", single.len(), single[0].title);
    }
}
