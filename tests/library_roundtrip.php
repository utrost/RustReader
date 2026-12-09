<?php
declare(strict_types=1);

// Called by check_library_roundtrip.py inside a disposable Library instance.
define('OC_CONSOLE', true);
require '/var/www/html/lib/base.php';

use OCA\Library\Service\ItemService;
use OCA\Library\Service\LibraryScanner;
use OCA\Library\Service\RootService;
use OCA\Library\Service\WriteBackService;
use OCA\Library\WriteBack\ProviderPatch;
use OCP\Files\IRootFolder;
use OCP\IDBConnection;
use OCP\IUserManager;
use OCP\IUserSession;
use OCP\Server;

function expectSame(mixed $actual, mixed $expected, string $field): void {
    if ($actual !== $expected) {
        throw new RuntimeException($field . ': expected ' . json_encode($expected)
            . ', got ' . json_encode($actual));
    }
}

if (getenv('LIBRARY_DISPOSABLE_FIXTURE') !== '1') {
    throw new RuntimeException('Run through the disposable round-trip fixture');
}
$input = json_decode(stream_get_contents(STDIN), true, flags: JSON_THROW_ON_ERROR);
$expected = $input['expected'];
$uid = 'rustreader-' . bin2hex(random_bytes(6));
$users = Server::get(IUserManager::class);
$user = $users->createUser($uid, bin2hex(random_bytes(24)));

try {
    Server::get(IUserSession::class)->setUser($user);
    $folder = Server::get(IRootFolder::class)->getUserFolder($uid)->newFolder('Round trip');
    $root = Server::get(RootService::class)->saveRoot($uid, '/Round trip', 'Round trip', true);
    $scanner = Server::get(LibraryScanner::class);
    $items = Server::get(ItemService::class);
    $writer = Server::get(WriteBackService::class);
    $db = Server::get(IDBConnection::class);
    $files = [];
    foreach ($input['books'] as $name => $book) {
        $files[$name] = $folder->newFile($name, base64_decode($book['original'], true));
    }
    $scan = $scanner->scan($uid, $root['id']);
    expectSame($scan['metadataErrors'], 0, 'Initial scan errors');
    $ids = [];
    foreach ($files as $name => $file) {
        $id = (int)$db->executeQuery(
            'SELECT i.id FROM *PREFIX*library_items i JOIN *PREFIX*library_files f ON i.library_file_id=f.id WHERE i.user_id=? AND f.file_id=?',
            [$uid, $file->getId()]
        )->fetchOne();
        $ids[$name] = $id;
        $first = $items->findItem($uid, $id);
        expectSame($first['title'], $expected['title'], "$name initial title");
        expectSame($first['publisher'], $expected['publisher'], "$name initial publisher");
        $items->updateItem($uid, $id, ['title' => $expected['curatedTitle']], $first['metadataRevision']);
        $file->putContent(base64_decode($input['books'][$name]['reader'], true));
    }
    $scan = $scanner->scan($uid, $root['id']);
    expectSame($scan['metadataErrors'], 0, 'Rescan errors');
    $results = [];
    foreach ($files as $name => $file) {
        $id = $ids[$name];
        $rescanned = $items->findItem($uid, $id);
        expectSame($rescanned['title'], $expected['curatedTitle'], "$name preserved curated title");
        expectSame($rescanned['fieldValues']['title'] ?? null, $expected['readerTitle'], "$name incoming title");
        if ($rescanned['scannerConflictCount'] < 1) {
            throw new RuntimeException("$name missing scanner conflict");
        }
        $items->updateItem($uid, $id, ['publisher' => $expected['libraryPublisher']], $rescanned['metadataRevision']);
        $current = $items->findItem($uid, $id);
        $intent = null;
        if ($current['extension'] === 'pdf') {
            // PDFs use reviewed provider write-back in Library 0.4. Supply a
            // deterministic approved receipt at the writer boundary.
            $record = $expected['providerRecord'];
            $receipt = [
                'provider' => $record['provider'], 'editionId' => $record['id'], 'url' => $record['url'],
                'before' => ['publisher' => $expected['publisher']],
                'after' => ['publisher' => $expected['libraryPublisher']],
            ];
            $intent = [
                'id' => bin2hex(random_bytes(16)), 'fileId' => (int)$file->getId(),
                'etag' => $file->getEtag(), 'revision' => $current['metadataRevision'],
                'patch' => ProviderPatch::fromReceipt($receipt),
            ];
        }
        $preview = $writer->preview($uid, $id, ['publisher'], $intent);
        expectSame($preview['review']['before']['publisher'], [$expected['publisher']], "$name preview before");
        expectSame($preview['review']['after']['publisher'], [$expected['libraryPublisher']], "$name preview after");
        $applied = $writer->apply($uid, $preview['id']);
        expectSame($applied['status'], 'applied', "$name write-back");
        $results[$name] = base64_encode($file->getContent());
    }
    echo json_encode($results, JSON_THROW_ON_ERROR);
} finally {
    $user->delete();
}
