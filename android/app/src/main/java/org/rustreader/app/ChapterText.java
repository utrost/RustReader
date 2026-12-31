package org.rustreader.app;

import android.graphics.Typeface;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.style.CharacterStyle;
import android.text.style.RelativeSizeSpan;
import android.text.style.StyleSpan;
import org.json.*;

// Native offsets have already been translated to Android's UTF-16 text units.
final class ChapterText {
  static final class Link extends CharacterStyle {
    final int chapter;
    final String fragment;

    Link(JSONArray target) throws JSONException {
      chapter = target.getInt(0);
      fragment = target.getString(1);
    }

    @Override
    public void updateDrawState(TextPaint paint) {
      paint.setUnderlineText(true);
    }
  }

  boolean publisher = true;
  Integer paper, ink;

  final class Colors extends CharacterStyle {
    final Integer fg, bg, block;

    Colors(Integer fg, Integer bg, Integer block) {
      this.fg = fg;
      this.bg = bg;
      this.block = block;
    }

    public void updateDrawState(TextPaint paint) {
      if (publisher) {
        if (fg != null) paint.setColor(fg);
      }
    }
  }

  final SpannableString text;
  final int[] offsets, headings, blocks;
  final String[] captions;
  final boolean imageOnly;
  final int anchor;

  ChapterText(String source) {
    text = new SpannableString(source);
    offsets = headings = new int[0];
    captions = new String[0];
    imageOnly = false;
    anchor = 0;
    blocks = new int[] {0};
  }

  ChapterText(String source, JSONObject metadata) throws JSONException {
    text = new SpannableString(source);
    paper = metadata.isNull("paper") ? null : metadata.getInt("paper");
    ink = metadata.isNull("ink") ? null : metadata.getInt("ink");
    JSONArray titles = metadata.getJSONArray("headings");
    headings = new int[titles.length()];
    for (int i = 0; i < headings.length; i++) headings[i] = titles.getInt(i);
    JSONArray figures = metadata.getJSONArray("figures");
    offsets = new int[figures.length()];
    captions = new String[figures.length()];
    for (int i = 0; i < offsets.length; i++) {
      JSONArray entry = figures.getJSONArray(i);
      offsets[i] = entry.getInt(0);
      captions[i] = entry.getString(1);
    }
    imageOnly = metadata.getBoolean("imageOnly");
    anchor = metadata.optInt("anchor");
    JSONArray spans = metadata.getJSONArray("spans"), links = metadata.getJSONArray("links");
    for (int i = 0; i < spans.length(); i++) {
      JSONArray entry = spans.getJSONArray(i);
      int start = entry.getInt(0), end = entry.getInt(1);
      int style = entry.getInt(2), heading = entry.getInt(3), link = entry.getInt(4);
      if (start < 0 || start >= end || end > text.length())
        throw new JSONException("Invalid EPUB text range");
      if ((style & 4) != 0) add(new android.text.style.TypefaceSpan("monospace"), start, end);
      if ((style & 3) != Typeface.NORMAL) add(new StyleSpan(style & 3), start, end);
      if (heading > 0)
        add(new RelativeSizeSpan(heading == 1 ? 1.35f : heading == 2 ? 1.22f : 1.10f), start, end);
      if (link >= 0) add(new Link(links.getJSONArray(link)), start, end);
      Integer fg = entry.isNull(5) ? null : entry.getInt(5),
          bg = entry.isNull(6) ? null : entry.getInt(6);
      Integer block = entry.isNull(7) ? null : entry.getInt(7);
      if (fg != null || bg != null || block != null) add(new Colors(fg, bg, block), start, end);
    }
    blocks = paragraphBlocks(source, headings, imageOnly);
  }

  // A single spine item can be an entire novel. Split only between paragraphs,
  // keep a heading with its following text, and keep every public anchor in
  // chapter coordinates. Small chapters need just one layout.
  private static int[] paragraphBlocks(String text, int[] headings, boolean imageOnly) {
    final int target = 16_384;
    if (imageOnly || text.length() <= target * 3) return new int[] {0};
    int[] starts = new int[1 + text.length() / target];
    int count = 1, start = 0, heading = 0;
    while (text.length() - start > target * 2) {
      int end = text.indexOf('\n', start + target);
      if (end < 0) break;
      while (end < text.length() && text.charAt(end) == '\n') end++;
      while (heading < headings.length && headings[heading + 1] < end) heading += 2;
      if (heading < headings.length && headings[heading] < end) {
        end = text.indexOf('\n', headings[heading + 1]);
        if (end < 0) break;
        while (end < text.length() && text.charAt(end) == '\n') end++;
      }
      if (end >= text.length()) break;
      starts[count++] = start = end;
    }
    return java.util.Arrays.copyOf(starts, count);
  }

  private void add(Object style, int start, int end) {
    text.setSpan(style, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
  }
}
