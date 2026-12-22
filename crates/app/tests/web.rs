//! Pictures from the web, served from this computer.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use markdown::web;

#[test]
fn a_picture_is_downloaded_once_without_cookies() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.png?size=2", listener.local_addr().unwrap());
    let (send, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap();
            send.send(String::from_utf8_lossy(&request[..n]).into_owned()).unwrap();
            let reply = "HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\npicture";
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    let (wake, woken) = channel();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake.send(()).unwrap());
    assert!(web::is_web(&url) && !web::is_web("assets/a.png"));
    assert_eq!(web::file(&url, &wake), None);
    woken.recv_timeout(Duration::from_secs(20)).unwrap();
    let file = web::file(&url, &wake).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"picture");
    let request = asked.recv().unwrap();
    assert!(request.starts_with("GET /a.png?size=2 "), "{request}");
    assert!(!request.contains("Cookie"));
    assert!(asked.try_recv().is_err());
    let _ = std::fs::remove_file(file);
}
