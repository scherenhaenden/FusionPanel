<?php
declare(strict_types=1);
$uid = (int)($argv[1] ?? 0);
if (!in_array($uid, [1001, 1002], true) || !function_exists('posix_geteuid') || posix_geteuid() !== $uid) {
    throw new RuntimeException('Unexpected fixture UID');
}
umask(0077);
$root = "/fixture/sites/site-$uid";
if (!mkdir($root, 0700)) throw new RuntimeException('Cannot create site');
if (file_put_contents("$root/private.txt", "site-$uid") === false) throw new RuntimeException('Cannot write private file');
$other = $uid === 1001 ? 1002 : 1001;
if (!symlink("/fixture/sites/site-$other/private.txt", "$root/cross-link")) throw new RuntimeException('Cannot create link');
$script = <<<'SCRIPT'
<?php
$uid = posix_geteuid();
$other = $uid === 1001 ? 1002 : 1001;
$own = file_get_contents(__DIR__ . '/private.txt');
$cross = @file_get_contents("/fixture/sites/site-$other/private.txt");
$link = @file_get_contents(__DIR__ . '/cross-link');
$shared = @file_get_contents('/fixture-tools/shared.txt');
$locked = @ini_set('open_basedir', '/');
echo "uid=$uid;own=$own;cross=" . ($cross === false ? 'blocked' : 'leaked')
    . ';link=' . ($link === false ? 'blocked' : 'leaked')
    . ';shared=' . ($shared === false ? 'blocked' : 'leaked')
    . ';locked=' . ($locked === false ? 'yes' : 'no');
SCRIPT;
if (file_put_contents("$root/index.php", $script) === false) throw new RuntimeException('Cannot write script');
