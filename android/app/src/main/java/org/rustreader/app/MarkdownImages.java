package org.rustreader.app;

import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import java.io.File;
import java.io.IOException;

/** Resolve Markdown image names through the user's document-provider directory grant. */
final class MarkdownImages {
  static final int PICK_FOLDER = 692;
  private final Context context;
  private final Uri document, tree;

  MarkdownImages(Context context, Uri document, SharedPreferences position) {
    this.context = context;
    this.document = document;
    String saved = position.getString("markdownImageFolder", null);
    tree = saved == null ? null : Uri.parse(saved);
  }

  static void remember(Context context, SharedPreferences position, Uri tree) {
    try {
      context
          .getContentResolver()
          .takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION);
    } catch (SecurityException temporaryOnly) {
      // The provider may grant access only for this session.
    }
    position.edit().putString("markdownImageFolder", tree.toString()).apply();
  }

  // Called by JNI after relative-path normalization. Ownership transfers to Rust.
  int openImage(String relative) {
    try {
      ParcelFileDescriptor fd;
      if ("file".equals(document.getScheme())) {
        File parent = new File(document.getPath()).getCanonicalFile().getParentFile();
        if (parent == null) return -1;
        File image = new File(parent, relative).getCanonicalFile();
        if (!image.toPath().startsWith(parent.toPath()) || !image.isFile()) return -1;
        fd = ParcelFileDescriptor.open(image, ParcelFileDescriptor.MODE_READ_ONLY);
      } else {
        if (tree == null) return -1;
        String id = DocumentsContract.getTreeDocumentId(tree);
        for (String part : relative.split("/")) {
          Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id);
          id = null;
          try (Cursor rows =
              context
                  .getContentResolver()
                  .query(
                      children,
                      new String[] {Document.COLUMN_DISPLAY_NAME, Document.COLUMN_DOCUMENT_ID},
                      null,
                      null,
                      null)) {
            while (rows != null && rows.moveToNext()) {
              if (part.equals(rows.getString(0))) {
                id = rows.getString(1);
                break;
              }
            }
          }
          if (id == null) return -1;
        }
        fd =
            context
                .getContentResolver()
                .openFileDescriptor(DocumentsContract.buildDocumentUriUsingTree(tree, id), "r");
      }
      return fd == null ? -1 : fd.detachFd();
    } catch (IOException | RuntimeException unavailable) {
      return -1;
    }
  }
}
