package org.rustreader.app;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.widget.*;
import java.io.IOException;
import java.io.InputStream;

/** Device-kit clipboard recipient for checking a copied PDF region across app boundaries. */
public final class PasteImage extends Activity {
  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    LinearLayout layout = new LinearLayout(this);
    layout.setOrientation(LinearLayout.VERTICAL);
    layout.setOnApplyWindowInsetsListener(
        (v, insets) -> {
          v.setPadding(
              insets.getSystemWindowInsetLeft(),
              insets.getSystemWindowInsetTop(),
              insets.getSystemWindowInsetRight(),
              insets.getSystemWindowInsetBottom());
          return insets;
        });
    Button paste = new Button(this);
    paste.setText("Paste RustReader image");
    layout.addView(paste);
    TextView size = new TextView(this);
    layout.addView(size);
    ImageView preview = new ImageView(this);
    preview.setAdjustViewBounds(true);
    layout.addView(preview);
    setContentView(layout);
    paste.setOnClickListener(
        v -> {
          try {
            ClipboardManager clipboard = getSystemService(ClipboardManager.class);
            ClipData clip = clipboard.getPrimaryClip();
            Uri image =
                clip == null || clip.getItemCount() == 0 ? null : clip.getItemAt(0).getUri();
            if (image == null
                || !"content".equals(image.getScheme())
                || !"org.rustreader.app.clipboard".equals(image.getAuthority())
                || !clip.getDescription().hasMimeType("image/png")) {
              size.setText("Copy a PDF region as an image in RustReader first.");
              preview.setImageDrawable(null);
              return;
            }
            try (InputStream input = getContentResolver().openInputStream(image)) {
              Bitmap bitmap = BitmapFactory.decodeStream(input);
              if (bitmap == null) throw new IOException("The clipboard image could not be decoded");
              preview.setImageBitmap(bitmap);
              size.setText("PNG · " + bitmap.getWidth() + " × " + bitmap.getHeight());
            }
          } catch (IOException | SecurityException e) {
            size.setText(e.getMessage());
            preview.setImageDrawable(null);
          }
        });
  }
}
