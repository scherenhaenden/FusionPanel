<?php
declare(strict_types=1);
$uid = (int)($argv[1] ?? 0);
if (!in_array($uid, [1001, 1002], true) || posix_geteuid() !== $uid) throw new RuntimeException('Unexpected UID');
$socket = "/fixture/sites/site-$uid/fpm.sock";
$stream = stream_socket_client("unix://$socket", $errno, $error, 5);
if (!$stream) throw new RuntimeException('FastCGI connection failed');
stream_set_timeout($stream, 5);
function send_record($stream, int $type, string $body): void {
    $record = pack('CCnnCC', 1, $type, 1, strlen($body), 0, 0) . $body;
    if (fwrite($stream, $record) !== strlen($record)) throw new RuntimeException('FastCGI write failed');
}
function read_bytes($stream, int $size): string {
    $out = '';
    while (strlen($out) < $size) {
        $part = fread($stream, $size - strlen($out));
        if ($part === false || $part === '') throw new RuntimeException('FastCGI read failed');
        $out .= $part;
    }
    return $out;
}
send_record($stream, 1, pack('nCxxxxx', 1, 0));
$params = '';
foreach (['SCRIPT_FILENAME' => "/fixture/sites/site-$uid/index.php", 'SCRIPT_NAME' => '/index.php',
    'REQUEST_METHOD' => 'GET', 'QUERY_STRING' => '', 'SERVER_PROTOCOL' => 'HTTP/1.1',
    'GATEWAY_INTERFACE' => 'CGI/1.1', 'REDIRECT_STATUS' => '200'] as $name => $value) {
    if (strlen($name) >= 128 || strlen($value) >= 128) throw new RuntimeException('Parameter too long');
    $params .= chr(strlen($name)) . chr(strlen($value)) . $name . $value;
}
send_record($stream, 4, $params);
send_record($stream, 4, '');
send_record($stream, 5, '');
$output = '';
for ($i = 0; $i < 128; $i++) {
    $header = unpack('Cversion/Ctype/nid/nlength/Cpadding/Creserved', read_bytes($stream, 8));
    if ($header['version'] !== 1 || $header['id'] !== 1) throw new RuntimeException('Invalid FastCGI header');
    $body = $header['length'] ? read_bytes($stream, $header['length']) : '';
    if ($header['padding']) read_bytes($stream, $header['padding']);
    if ($header['type'] === 6) $output .= $body;
    elseif ($header['type'] === 7) throw new RuntimeException('FastCGI stderr');
    elseif ($header['type'] === 3) {
        $expected = "uid=$uid;own=site-$uid;cross=blocked;link=blocked;shared=blocked;locked=yes";
        if (!str_ends_with($output, $expected) || strlen($body) !== 8 || substr($body, 0, 5) !== str_repeat("\0", 5))
            throw new RuntimeException('FPM confinement assertion failed');
        echo "UID $uid: real FPM worker served own site and blocked cross-site paths\n";
        exit(0);
    }
    if (strlen($output) > 65536) throw new RuntimeException('FastCGI output exceeded limit');
}
throw new RuntimeException('FastCGI response incomplete');
