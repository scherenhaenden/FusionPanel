<?php
declare(strict_types=1);
$uid = (int)($argv[1] ?? 0);
if (!in_array($uid, [1001, 1002], true) || !function_exists('posix_geteuid') || posix_geteuid() !== $uid) {
    throw new RuntimeException('Unexpected fixture UID');
}
if (ini_get('open_basedir') !== '') throw new RuntimeException('CLI must not have PHP path restrictions');
if (file_get_contents("/fixture/sites/site-$uid/private.txt") !== "site-$uid" ||
    file_get_contents('/fixture-tools/shared.txt') !== "shared-marker\n") {
    throw new RuntimeException('Own or shared file inaccessible');
}
$other = $uid === 1001 ? 1002 : 1001;
foreach (["/fixture/sites/site-$other/private.txt", "/fixture/sites/site-$uid/cross-link"] as $path) {
    error_clear_last();
    $value = @file_get_contents($path);
    $error = error_get_last();
    if ($value !== false || !str_contains($error['message'] ?? '', 'Permission denied')) {
        throw new RuntimeException('Expected OS permission denial');
    }
}
$status = file_get_contents('/proc/1/status');
if (!preg_match('/^Uid:\s+' . $uid . '\s+' . $uid . '\s+' . $uid . '\s+' . $uid . '\s*$/m', $status)) {
    throw new RuntimeException('FPM master has unexpected UID');
}
echo "UID $uid: OS denied direct and symlink access; master UID verified\n";
