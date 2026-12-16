//! Real BIND DNSSEC acceptance using unprivileged high ports and temp files.
use super::*;
use std::net::TcpListener;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};

struct BindTools {
    root: PathBuf,
    libs: String,
    control_port: u16,
    key: PathBuf,
    config: PathBuf,
    fail_next_reload: AtomicBool,
}
impl BindTools {
    fn binary(&self, name: &str) -> Result<PathBuf, String> {
        if !matches!(
            name,
            "named"
                | "named-checkzone"
                | "named-checkconf"
                | "dnssec-keygen"
                | "dnssec-signzone"
                | "dnssec-verify"
                | "rndc"
                | "dig"
        ) {
            return Err("unsupported fixture tool".into());
        }
        ["usr/bin", "usr/sbin", "bin", "sbin"]
            .iter()
            .map(|dir| self.root.join(dir).join(name))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("missing real BIND tool {name}"))
    }
    fn command(&self, name: &str) -> Result<Command, String> {
        let mut command = Command::new(self.binary(name)?);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C")
            .env("LD_LIBRARY_PATH", &self.libs)
            .stdin(Stdio::null())
            .stderr(Stdio::inherit());
        Ok(command)
    }
    fn invoke(&self, name: &str, args: &[&str]) -> Result<String, String> {
        let mut cmd = self.command(name)?;
        if name == "named-checkconf" {
            cmd.arg("-z").arg(&self.config);
        } else if name == "rndc" {
            let port = if args.first() == Some(&"reload")
                && self.fail_next_reload.swap(false, Ordering::SeqCst)
            {
                1
            } else {
                self.control_port
            };
            cmd.args(["-s", "127.0.0.1", "-p", &port.to_string(), "-k"])
                .arg(&self.key)
                .args(args);
        } else {
            cmd.args(args);
        }
        let mut child = cmd
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let stdout = child.stdout.take().ok_or("missing tool output")?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let result = stdout.take(65537).read_to_end(&mut out).map(|_| out);
            let _ = tx.send(result);
        });
        let out = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(out)) if out.len() <= 65536 => out,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} timed out or exceeded output"));
            }
        };
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("{name} exited with {status}"));
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }
}
impl HostCommandRunner for BindTools {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        self.invoke(program, args).map(|_| ())
    }
    fn output(&self, program: &str, args: &[&str]) -> Result<String, String> {
        self.invoke(program, args)
    }
}
struct Named(Child);
impl Drop for Named {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
fn fixture_path(root: &Path, path: &Path, directory: bool) -> Result<(), String> {
    let owner = fs::metadata(root).map_err(|e| e.to_string())?.uid();
    if !path.starts_with(root) || fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("invalid fixture path".into());
    }
    for p in path.ancestors().take_while(|p| p.starts_with(root)) {
        let m = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if m.uid() != owner || m.mode() & 0o022 != 0 {
            return Err("unprotected fixture path".into());
        }
    }
    let m = fs::metadata(path).map_err(|e| e.to_string())?;
    if (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err("wrong path type".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires extracted BIND tools and libraries"]
fn real_bind_dnssec_sign_reload_and_rollback() {
    let bind_root =
        PathBuf::from(std::env::var_os("FP_BIND_ROOT").expect("BLOCKED: BIND tools required"));
    let libs = std::env::var("FP_BIND_LIBS").expect("BIND libraries required");
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let key_dir = root.join("keys");
    fs::create_dir(&key_dir).unwrap();
    let unsigned = root.join("unsigned.zone");
    let signed = root.join("signed.zone");
    let key = root.join("rndc.key");
    let config = root.join("named.conf");
    let control = free_port();
    let dns_port = loop {
        let p = free_port();
        if p != control {
            break p;
        }
    };
    let tools = BindTools {
        root: bind_root,
        libs,
        control_port: control,
        key: key.clone(),
        config: config.clone(),
        fail_next_reload: AtomicBool::new(false),
    };
    let zone = |serial: u32, address: &str| {
        format!(
        "$TTL 300\n@ IN SOA ns.example.test. hostmaster.example.test. {serial} 60 60 3600 60\n@ IN NS ns.example.test.\nns IN A 192.0.2.1\nwww IN A {address}\n"
    )
    };
    fs::write(&unsigned, zone(1, "192.0.2.10")).unwrap();
    fs::write(&signed, zone(0, "192.0.2.9")).unwrap();
    fs::write(&key, "key \"fixture\" { algorithm hmac-sha256; secret \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"; };\n").unwrap();
    fs::write(&config, format!(
        "include \"{}\";\noptions {{ directory \"{}\"; listen-on port {dns_port} {{ 127.0.0.1; }}; listen-on-v6 {{ none; }}; recursion no; dnssec-validation no; pid-file \"{}/named.pid\"; session-keyfile \"{}/session.key\"; managed-keys-directory \"{}\"; }};\ncontrols {{ inet 127.0.0.1 port {control} allow {{ 127.0.0.1; }} keys {{ \"fixture\"; }}; }};\nzone \"example.test\" {{ type primary; file \"{}\"; }};\n",
        key.display(),root.display(),root.display(),root.display(),root.display(),signed.display()
    )).unwrap();
    for ksk in [false, true] {
        let mut args = vec!["-a", "ECDSAP256SHA256", "-K", path_str(&key_dir).unwrap()];
        if ksk {
            args.extend(["-f", "KSK"]);
        }
        args.push("example.test");
        tools.invoke("dnssec-keygen", &args).unwrap();
    }
    let child = tools
        .command("named")
        .unwrap()
        .args(["-g", "-n", "2", "-c"])
        .arg(&config)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut named = Named(child);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if tools.invoke("rndc", &["status"]).is_ok() {
            break;
        }
        assert!(
            named.0.try_wait().unwrap().is_none(),
            "isolated named exited"
        );
        assert!(Instant::now() < deadline, "isolated named did not start");
        std::thread::sleep(Duration::from_millis(200));
    }
    let signing = BindSigningConfig {
        domain: "example.test".into(),
        unsigned_zone: unsigned.clone(),
        key_dir,
        signed_zone: signed.clone(),
    };
    let validate = |p: &Path, dir| fixture_path(&root, p, dir);
    sign_bind_zone_checked(&signing, &tools, validate).unwrap();
    let query = |name: &str, kind: &str| {
        tools
            .invoke(
                "dig",
                &[
                    "@127.0.0.1",
                    "-p",
                    &dns_port.to_string(),
                    name,
                    kind,
                    "+dnssec",
                    "+noall",
                    "+answer",
                    "+time=2",
                    "+tries=1",
                ],
            )
            .unwrap()
    };
    let keys = query("example.test", "DNSKEY");
    assert!(
        keys.contains("DNSKEY") && keys.contains("RRSIG"),
        "DNSSEC answers missing"
    );
    let original = fs::read(&signed).unwrap();
    assert!(query("www.example.test", "A").contains("192.0.2.10"));
    fs::write(&unsigned, zone(2, "192.0.2.11")).unwrap();
    tools.fail_next_reload.store(true, Ordering::SeqCst);
    let error = sign_bind_zone_checked(&signing, &tools, validate).unwrap_err();
    assert!(error.contains("previous zone restored"), "{error}");
    assert!(!tools.fail_next_reload.load(Ordering::SeqCst));
    assert_eq!(fs::read(&signed).unwrap(), original);
    assert!(query("www.example.test", "A").contains("192.0.2.10"));
    // The failed reload was real; rollback reloaded the old zone through rndc.
    drop(named);
}
