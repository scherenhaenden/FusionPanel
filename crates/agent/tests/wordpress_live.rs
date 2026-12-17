#![forbid(unsafe_code)]
use agent::wordpress_driver::{
    install_wordpress_with_runner, update_wordpress_with_runner, DockerWordPressRunner,
};
use fusionpanel_agent_protocol::{WordPressInstallPayload, WordPressUpdatePayload};
use std::process::Command;
use uuid::Uuid;

struct Container(String);
impl Drop for Container {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rm", "-f", &self.0]).output();
    }
}

fn php(container: &str, code: &str) {
    let output = Command::new("docker")
        .args(["exec", container, "php", "-r", code])
        .output()
        .expect("run PHP in the disposable WordPress container");
    assert!(output.status.success(), "WordPress PHP fixture failed");
}

#[test]
#[ignore = "requires hosted disposable Docker, MariaDB and WordPress fixtures"]
fn real_wordpress_failed_update_restores_content() {
    let image = std::env::var("FP_S47_WORDPRESS_IMAGE").expect("fixture image");
    let db_host = std::env::var("FP_S47_DB_HOST").expect("fixture database address");
    let broken = std::env::var("FP_S47_BROKEN_IMAGE").expect("broken fixture image");
    let version = std::env::var("FP_S47_WORDPRESS_VERSION").expect("fixture version");
    let base = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let name = format!("fp-s47-{}", Uuid::new_v4().simple());
    let _cleanup = Container(name.clone());
    let instance_id = Uuid::new_v4();
    let site_id = Uuid::new_v4();
    let root = "/sites/wordpress".to_string();
    let install = WordPressInstallPayload {
        instance_id,
        site_id,
        domain: "wp.example.test".into(),
        title: "Sprint 47".into(),
        admin_user: "fixtureadmin".into(),
        admin_email: "fixture@example.test".into(),
        admin_password: "FixtureAdminPass123!".into(),
        db_host: db_host.clone(),
        db_port: 3306,
        db_name: "wpdb".into(),
        db_user: "wpuser".into(),
        db_password: "FixtureDatabasePass123!".into(),
        runtime_version: version.clone(),
        container_image: image,
        container_name: name.clone(),
        host_port: port,
        document_root: root.clone(),
    };
    install_wordpress_with_runner(base.path(), &DockerWordPressRunner, &install)
        .expect("install real WordPress");
    php(&name, "define('WP_INSTALLING', true); require '/var/www/html/wp-load.php'; require '/var/www/html/wp-admin/includes/upgrade.php'; wp_install('Sprint 47', 'fixtureadmin', 'fixture@example.test', true, '', 'FixtureAdminPass123!'); $id = wp_insert_post(['post_title'=>'Preserved S47 content','post_content'=>'fixture-data','post_status'=>'publish']); if (!$id) exit(1);");
    let update = WordPressUpdatePayload {
        instance_id,
        site_id,
        domain: "wp.example.test".into(),
        current_version: version.clone(),
        target_version: "99.0.0".into(),
        target_image: broken,
        container_name: name.clone(),
        host_port: port,
        document_root: root,
        restore_point_id: Uuid::new_v4(),
        db_host,
        db_port: 3306,
        db_name: "wpdb".into(),
        db_user: "wpuser".into(),
        db_password: "FixtureDatabasePass123!".into(),
    };
    let (error, result) =
        update_wordpress_with_runner(base.path(), &DockerWordPressRunner, &update)
            .expect_err("the deliberately broken image must fail");
    assert_eq!(
        error.code, "wordpress_update_rolled_back",
        "{}",
        error.message
    );
    assert!(result.rolled_back);
    assert_eq!(result.runtime_version, version);
    php(&name, "require '/var/www/html/wp-load.php'; $p = get_posts(['title'=>'Preserved S47 content','post_type'=>'post','post_status'=>'publish']); if (count($p) !== 1 || $p[0]->post_content !== 'fixture-data') exit(1);");
    let status = Command::new("curl")
        .args([
            "-fsS",
            "--max-time",
            "10",
            &format!("http://127.0.0.1:{port}/"),
        ])
        .output()
        .unwrap()
        .status;
    assert!(status.success(), "restored WordPress must serve HTTP");
}
