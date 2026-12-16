<?php
declare(strict_types=1);
$uid = (int)($argv[1] ?? 0);
if (!in_array($uid, [1001, 1002], true) || posix_geteuid() !== $uid) throw new RuntimeException('Unexpected UID');
$root = "/fixture/sites/site-$uid";
if (!is_dir($root)) exit(0);
foreach (['fpm.sock', 'index.php', 'private.txt', 'cross-link'] as $name) {
    $file = "$root/$name";
    if ((file_exists($file) || is_link($file)) && !unlink($file)) throw new RuntimeException('Cleanup failed');
}
if (!rmdir($root)) throw new RuntimeException('Site cleanup failed');
