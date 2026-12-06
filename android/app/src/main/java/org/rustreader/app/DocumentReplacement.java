package org.rustreader.app;

import android.content.Context;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.*;
import java.nio.channels.FileChannel;
import java.security.*;
import java.util.Arrays;

final class DocumentReplacement {
  private static byte[] copy(InputStream input, OutputStream output) throws IOException {
    MessageDigest digest;
    try {
      digest = MessageDigest.getInstance("SHA-256");
    } catch (NoSuchAlgorithmException e) {
      throw new AssertionError(e);
    }
    byte[] buffer = new byte[65536];
    int count;
    while ((count = input.read(buffer)) != -1) {
      digest.update(buffer, 0, count);
      if (output != null) output.write(buffer, 0, count);
    }
    return digest.digest();
  }

  private static byte[] read(Context context, Uri uri, OutputStream output) throws IOException {
    try (InputStream input = context.getContentResolver().openInputStream(uri)) {
      if (input == null) throw new IOException("Cannot read the open book.");
      return copy(input, output);
    }
  }

  private static byte[] write(File input, FileOutputStream output) throws IOException {
    FileChannel channel = output.getChannel();
    channel.position(0);
    try (FileInputStream source = new FileInputStream(input)) {
      byte[] digest = copy(source, output);
      channel.truncate(channel.position());
      channel.force(true);
      return digest;
    }
  }

  private static FileOutputStream writable(Context context, Uri uri) throws IOException {
    ParcelFileDescriptor fd = context.getContentResolver().openFileDescriptor(uri, "rw");
    if (fd == null) throw new IOException("The provider did not grant write access.");
    return new ParcelFileDescriptor.AutoCloseOutputStream(fd);
  }

  static synchronized void save(Context context, Uri uri, boolean pdf, String old, String changed)
      throws IOException {
    File recovery = context.getExternalFilesDir(android.os.Environment.DIRECTORY_DOCUMENTS);
    if (recovery == null) recovery = context.getFilesDir();
    File backup = File.createTempFile("rustreader-original-", pdf ? ".pdf" : ".epub", recovery);
    File edited = null;
    boolean retainBackup = false;
    try {
      byte[] original;
      try (FileOutputStream stream = new FileOutputStream(backup)) {
        original = read(context, uri, stream);
        stream.getFD().sync();
      }
      edited = File.createTempFile("metadata-", ".book", context.getCacheDir());
      try (ParcelFileDescriptor fd =
          ParcelFileDescriptor.open(backup, ParcelFileDescriptor.MODE_READ_ONLY)) {
        Native.saveEditedBook(fd.getFd(), pdf, old, changed, edited.getAbsolutePath());
      }
      // "rw" leaves the original intact until the descriptor and snapshot are checked.
      try {
        byte[] saved;
        try (FileOutputStream output = writable(context, uri)) {
          output.getChannel().position(0);
          if (!Arrays.equals(original, read(context, uri, null)))
            throw new IOException(
                "The open book changed while saving. Reopen the metadata editor.");
          retainBackup = true;
          saved = write(edited, output);
        }
        // Some providers only commit a write when the descriptor closes.
        if (!Arrays.equals(saved, read(context, uri, null)))
          throw new IOException("The saved book could not be verified.");
      } catch (IOException | RuntimeException failure) {
        if (retainBackup) {
          try (FileOutputStream output = writable(context, uri)) {
            write(backup, output);
          }
          if (Arrays.equals(original, read(context, uri, null))) retainBackup = false;
        }
        throw failure;
      }
      retainBackup = false;
    } catch (IOException | RuntimeException failure) {
      if (retainBackup)
        throw new IOException(
            "Saving failed. Original book retained at " + backup.getAbsolutePath(), failure);
      throw failure;
    } finally {
      if (edited != null) edited.delete();
      if (!retainBackup) backup.delete();
    }
  }
}
