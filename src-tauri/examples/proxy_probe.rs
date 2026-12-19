//! 代理链路探针：在进程内启动最小的本地 HTTP CONNECT 与 SOCKS5 代理，
//! 验证 NcmClient 通过代理访问网易云 API、切换直连以及非法代理校验。
//!
//! 运行：`cargo run --example proxy_probe`

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use directories::ProjectDirs;
use netease_linux_lib::ncm_api::NcmClient;

fn relay(mut client: TcpStream, mut upstream: TcpStream) {
    let _ = client.set_read_timeout(None);
    let Ok(mut client_read) = client.try_clone() else {
        return;
    };
    let Ok(mut upstream_write) = upstream.try_clone() else {
        return;
    };
    let forward = thread::spawn(move || {
        let _ = std::io::copy(&mut client_read, &mut upstream_write);
        let _ = upstream_write.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut upstream, &mut client);
    let _ = client.shutdown(Shutdown::Write);
    let _ = forward.join();
}

fn read_line_crlf(stream: &mut TcpStream) -> Option<String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(1) => {
                line.push(byte[0]);
                if line.ends_with(b"\r\n") {
                    return String::from_utf8(line).ok();
                }
            }
            _ => return None,
        }
    }
}

fn handle_connect(mut client: TcpStream, hits: Arc<AtomicUsize>) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(request_line) = read_line_crlf(&mut client) else {
        return;
    };
    // 读完请求头，直到空行
    while let Some(line) = read_line_crlf(&mut client) {
        if line == "\r\n" {
            break;
        }
    }
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return;
    };
    if method != "CONNECT" {
        let _ = client.write_all(b"HTTP/1.1 405 Method Not Allowed\r\n\r\n");
        return;
    }
    let Ok(upstream) = TcpStream::connect(target) else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
        return;
    };
    hits.fetch_add(1, Ordering::SeqCst);
    eprintln!("[http-proxy] CONNECT {target}");
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }
    relay(client, upstream);
}

fn spawn_http_proxy() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind http proxy");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let hits = hits_clone.clone();
            thread::spawn(move || handle_connect(stream, hits));
        }
    });
    (port, hits)
}

fn handle_socks5(mut client: TcpStream, hits: Arc<AtomicUsize>) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    let mut greeting = [0u8; 2];
    if client.read_exact(&mut greeting).is_err() || greeting[0] != 5 {
        return;
    }
    let mut methods = vec![0u8; greeting[1] as usize];
    if client.read_exact(&mut methods).is_err() {
        return;
    }
    if client.write_all(&[5, 0]).is_err() {
        return;
    }
    let mut req = [0u8; 4];
    if client.read_exact(&mut req).is_err() || req[0] != 5 || req[1] != 1 {
        return;
    }
    let host = match req[3] {
        1 => {
            let mut ip = [0u8; 4];
            if client.read_exact(&mut ip).is_err() {
                return;
            }
            Ipv4Addr::from(ip).to_string()
        }
        3 => {
            let mut len = [0u8; 1];
            if client.read_exact(&mut len).is_err() {
                return;
            }
            let mut domain = vec![0u8; len[0] as usize];
            if client.read_exact(&mut domain).is_err() {
                return;
            }
            String::from_utf8_lossy(&domain).into_owned()
        }
        4 => {
            let mut ip = [0u8; 16];
            if client.read_exact(&mut ip).is_err() {
                return;
            }
            Ipv6Addr::from(ip).to_string()
        }
        _ => return,
    };
    let mut port_bytes = [0u8; 2];
    if client.read_exact(&mut port_bytes).is_err() {
        return;
    }
    let port = u16::from_be_bytes(port_bytes);
    let target = format!("{host}:{port}");
    let Ok(upstream) = TcpStream::connect(&target) else {
        let _ = client.write_all(&[5, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
        return;
    };
    hits.fetch_add(1, Ordering::SeqCst);
    eprintln!("[socks5-proxy] CONNECT {target}");
    let _ = client.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]);
    relay(client, upstream);
}

fn spawn_socks5_proxy() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind socks5 proxy");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let hits = hits_clone.clone();
            thread::spawn(move || handle_socks5(stream, hits));
        }
    });
    (port, hits)
}

#[tokio::main]
async fn main() {
    let mut failures = 0usize;
    let check = |cond: bool, msg: &str, failures: &mut usize| {
        if cond {
            println!("[ OK ] {msg}");
        } else {
            *failures += 1;
            println!("[FAIL] {msg}");
        }
    };

    let config_dir = ProjectDirs::from("com", "netease-linux", "netease-linux")
        .expect("project dirs")
        .config_dir()
        .to_path_buf();
    let client = NcmClient::new(&config_dir).expect("create NcmClient");

    let (http_port, http_hits) = spawn_http_proxy();
    let (socks_port, socks_hits) = spawn_socks5_proxy();

    // 1. 非法代理地址被拒绝
    let invalid = client.set_proxy(Some("ftp://127.0.0.1:21"));
    check(invalid.is_err(), "invalid proxy scheme rejected", &mut failures);
    check(
        client.set_proxy(Some("http://127.0.0.1")).is_err(),
        "proxy without port rejected",
        &mut failures,
    );

    // 2. HTTP 代理
    client
        .set_proxy(Some(&format!("http://127.0.0.1:{http_port}")))
        .expect("set http proxy");
    match client.toplist().await {
        Ok(charts) => {
            check(!charts.is_empty(), "toplist via HTTP proxy returns charts", &mut failures);
            check(
                http_hits.load(Ordering::SeqCst) >= 1,
                "HTTP proxy received CONNECT",
                &mut failures,
            );
        }
        Err(err) => {
            failures += 1;
            println!("[FAIL] toplist via HTTP proxy failed: {err}");
        }
    }

    // 3. SOCKS5 代理
    client
        .set_proxy(Some(&format!("socks5://127.0.0.1:{socks_port}")))
        .expect("set socks5 proxy");
    match client.toplist().await {
        Ok(charts) => {
            check(!charts.is_empty(), "toplist via SOCKS5 proxy returns charts", &mut failures);
            check(
                socks_hits.load(Ordering::SeqCst) >= 1,
                "SOCKS5 proxy received CONNECT",
                &mut failures,
            );
        }
        Err(err) => {
            failures += 1;
            println!("[FAIL] toplist via SOCKS5 proxy failed: {err}");
        }
    }

    // 4. 恢复直连：代理命中数不再增长，接口仍可用
    let before = http_hits.load(Ordering::SeqCst) + socks_hits.load(Ordering::SeqCst);
    client.set_proxy(None).expect("clear proxy");
    match client.toplist().await {
        Ok(charts) => check(!charts.is_empty(), "toplist direct after clearing proxy", &mut failures),
        Err(err) => {
            failures += 1;
            println!("[FAIL] direct toplist failed: {err}");
        }
    }
    let after = http_hits.load(Ordering::SeqCst) + socks_hits.load(Ordering::SeqCst);
    check(before == after, "no proxy traffic after clearing proxy", &mut failures);

    println!("\nfailures={failures}");
    if failures > 0 {
        std::process::exit(1);
    }
}
