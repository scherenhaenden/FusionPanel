//! Real user-space PHP-FPM pool routing. UID isolation requires a privileged host gate.
use super::*;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::process::Child;

struct Fpm(Child);
impl Drop for Fpm {
    fn drop(&mut self) {
        // Let the master reap its workers before releasing the fixture directory.
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        let _ = Command::new("/bin/kill")
            .args(["-TERM", &self.0.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn record(stream: &mut UnixStream, kind: u8, data: &[u8]) {
    assert!(data.len() <= u16::MAX as usize);
    let size = (data.len() as u16).to_be_bytes();
    stream
        .write_all(&[1, kind, 0, 1, size[0], size[1], 0, 0])
        .unwrap();
    stream.write_all(data).unwrap();
}

fn length(out: &mut Vec<u8>, len: usize) {
    if len < 128 {
        out.push(len as u8);
    } else {
        out.extend_from_slice(&((len as u32) | 0x8000_0000).to_be_bytes());
    }
}

fn request(socket: &Path, script: &Path) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    record(&mut stream, 1, &[0, 1, 0, 0, 0, 0, 0, 0]);
    let script = script.to_str().unwrap();
    let mut params = Vec::new();
    for (name, value) in [
        ("SCRIPT_FILENAME", script),
        ("SCRIPT_NAME", "/index.php"),
        ("REQUEST_METHOD", "GET"),
        ("QUERY_STRING", ""),
        ("SERVER_PROTOCOL", "HTTP/1.1"),
        ("GATEWAY_INTERFACE", "CGI/1.1"),
        ("REDIRECT_STATUS", "200"),
    ] {
        length(&mut params, name.len());
        length(&mut params, value.len());
        params.extend_from_slice(name.as_bytes());
        params.extend_from_slice(value.as_bytes());
    }
    record(&mut stream, 4, &params);
    record(&mut stream, 4, &[]);
    record(&mut stream, 5, &[]);
    let mut output = Vec::new();
    for _ in 0..128 {
        let mut header = [0; 8];
        stream.read_exact(&mut header).unwrap();
        assert_eq!(header[0], 1);
        assert_eq!(&header[2..4], &[0, 1]);
        let len = u16::from_be_bytes([header[4], header[5]]) as usize;
        let mut body = vec![0; len];
        stream.read_exact(&mut body).unwrap();
        let mut padding = vec![0; header[6] as usize];
        stream.read_exact(&mut padding).unwrap();
        if header[1] == 6 {
            output.extend_from_slice(&body);
            assert!(output.len() <= 65536);
        } else if header[1] == 3 {
            assert_eq!(body.len(), 8);
            assert_eq!(&body[..5], &[0, 0, 0, 0, 0]);
            return String::from_utf8(output).unwrap();
        } else {
            assert_eq!(header[1], 7);
            panic!("FastCGI stderr: {}", String::from_utf8_lossy(&body));
        }
    }
    panic!("FastCGI response exceeded record limit")
}

#[test]
#[ignore = "requires an explicitly supplied real PHP-FPM executable"]
fn real_fpm_pools_serve_distinct_tenants() {
    let binary = PathBuf::from(std::env::var_os("FP_TEST_FPM").expect("BLOCKED: PHP-FPM required"));
    let user = std::env::var("FP_TEST_USER").expect("fixture user required");
    assert!(unix_name(&user));
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let config = root.join("fpm.conf");
    let mut contents = format!(
        "[global]\ndaemonize = no\npid = {0}/fpm.pid\nerror_log = {0}/fpm.log\n",
        root.display()
    );
    let mut sockets = Vec::new();
    let mut scripts = Vec::new();
    for (id, label) in [
        (Uuid::from_u128(1), "tenant-a"),
        (Uuid::from_u128(2), "tenant-b"),
    ] {
        let socket = root.join(format!("{label}.sock"));
        let site_root = root.join(label);
        fs::create_dir(&site_root).unwrap();
        fs::write(site_root.join("private.txt"), format!("{label}-private")).unwrap();
        let other = if label == "tenant-a" {
            "tenant-b"
        } else {
            "tenant-a"
        };
        let target = PhpPoolTarget {
            site_id: id,
            user: user.clone(),
            uid: 1,
            nginx_user: user.clone(),
            site_root: site_root.clone(),
            pool_directory: root.clone(),
            nginx_include: root.join(format!("{label}.nginx")),
            fpm_binary: binary.clone(),
            fpm_config: config.clone(),
            fpm_service: "php-test-fpm.service".into(),
        };
        let (pool, nginx) = render_php_pool(&target, socket.to_str().unwrap());
        assert!(nginx.contains(&format!("fastcgi_pass unix:{};", socket.display())));
        contents.push_str(&pool);
        std::os::unix::fs::symlink(
            root.join(other).join("private.txt"),
            site_root.join("cross-link"),
        )
        .unwrap();
        let script = site_root.join("index.php");
        let body = format!(
            "<?php $own = file_get_contents(__DIR__ . '/private.txt'); $cross = @file_get_contents(__DIR__ . '/../{other}/private.txt'); $link = @file_get_contents(__DIR__ . '/cross-link'); $widen = @ini_set('open_basedir', '/'); echo $own . ':' . ($cross === false ? 'blocked' : 'leaked') . ':' . ($link === false ? 'blocked' : 'leaked') . ':' . ($widen === false ? 'locked' : 'widened');"
        );
        fs::write(&script, body).unwrap();
        sockets.push(socket);
        scripts.push(script);
    }
    fs::write(&config, contents).unwrap();
    let child = Command::new(&binary)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env(
            "LD_LIBRARY_PATH",
            std::env::var_os("FP_TEST_FPM_LIBS").unwrap_or_default(),
        )
        .args(["-n", "-F", "-y"])
        .arg(&config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            fs::File::create(root.join("fpm-stderr.log")).unwrap(),
        ))
        .spawn()
        .unwrap();
    let mut fpm = Fpm(child);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !sockets.iter().all(|p| p.exists()) {
        assert!(
            fpm.0.try_wait().unwrap().is_none(),
            "PHP-FPM exited: {:?}",
            fs::read_to_string(root.join("fpm.log"))
        );
        assert!(Instant::now() < deadline, "PHP-FPM startup timed out");
        std::thread::sleep(Duration::from_millis(100));
    }
    // The test runner can read both files. PHP must reject the other site.
    assert_eq!(
        fs::read(root.join("tenant-b/private.txt")).unwrap(),
        b"tenant-b-private"
    );
    assert!(request(&sockets[0], &scripts[0]).ends_with("tenant-a-private:blocked:blocked:locked"));
    assert!(request(&sockets[1], &scripts[1]).ends_with("tenant-b-private:blocked:blocked:locked"));
    drop(fpm);
}

#[test]
#[ignore = "exports production-rendered pool settings for hosted non-root UID acceptance"]
fn export_nonroot_container_pools() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let output =
        PathBuf::from(std::env::var_os("FP_UID_RENDER_DIR").expect("fixture output required"));
    assert!(output.is_absolute() && output.is_dir());
    for uid in [1001, 1002] {
        let root = PathBuf::from(format!("/fixture/sites/site-{uid}"));
        let socket = root.join("fpm.sock");
        let target = PhpPoolTarget {
            site_id: Uuid::from_u128(uid.into()),
            user: format!("tenant{uid}"),
            uid,
            nginx_user: "www-data".into(),
            site_root: root,
            pool_directory: "/fixture/config".into(),
            nginx_include: "/fixture/config/nginx.conf".into(),
            fpm_binary: "/usr/local/sbin/php-fpm".into(),
            fpm_config: "/fixture/config/fpm.conf".into(),
            fpm_service: "php-fpm.service".into(),
        };
        let (pool, _) = render_php_pool(&target, socket.to_str().unwrap());
        // Container runtime supplies the UID. A non-root master cannot chown
        // sockets or switch identities, so omit only those directives.
        let settings = pool
            .lines()
            .filter(|line| {
                !["user =", "group =", "listen.owner =", "listen.group ="]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
            })
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(output.join(format!("site-{uid}.conf")),
            format!("[global]\ndaemonize = no\npid = /tmp/fpm.pid\nerror_log = /dev/stderr\n{settings}\n")).unwrap();
    }
}
