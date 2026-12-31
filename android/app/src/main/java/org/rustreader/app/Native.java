package org.rustreader.app;

import java.io.IOException;

final class Native {
  static {
    System.loadLibrary("rustreader_android");
  }

  static native String passageQuote(String chapter, int offset) throws IOException;

  static native int passageOffset(String chapter, String quote) throws IOException;

  static native boolean passageConflict(String local, String baseline, String incoming)
      throws IOException;

  static native String checkedEdition(String json) throws IOException;

  static native String define(int fd, String word) throws IOException;

  static native void annotatedCopy(int fd, String library, String notes, String output)
      throws IOException;

  static native float[] contentBounds(int width, int height, int[] pixels);

  static native float[] readingBounds(
      float[] content, float previousWidth, float nextWidth, float padding);

  interface Transfer {
    boolean active(long bytes);
  }

  static native String cloudPassage(
      String address, String user, String password, String file, String revision, String body)
      throws IOException;

  static native String cloudNotes(
      String address, String user, String password, String file, String revision, String body)
      throws IOException;

  static native String cloudCatalogue(
      String address, String user, String password, String page, String query) throws IOException;

  static native byte[] cloudCover(String address, String user, String password, String href)
      throws IOException;

  static native void cloudCheckAddress(String address) throws IOException;

  static native String cloudFolder(String address, String user, String password, String folder)
      throws IOException;

  static native String cloudBook(
      String address, String user, String password, String selection, boolean link)
      throws IOException;

  interface UploadCheckpoint {
    String save(String entry);
  }

  static native String syncEditedBook(
      String address,
      String user,
      String password,
      String entry,
      String etag,
      String snapshot,
      String previousHash,
      String hash,
      String newName,
      UploadCheckpoint checkpoint)
      throws IOException;

  static native String cloudDownload(
      String address,
      String user,
      String password,
      String entry,
      String temporary,
      boolean catalogue,
      Transfer progress)
      throws IOException;

  static native float[] pdfPageSize(long id, int page) throws IOException;

  static native void adjustCrop(
      float[] original,
      float fromX,
      float fromY,
      float toX,
      float toY,
      float radiusX,
      float radiusY,
      float[] result);

  static native long openPdf(int fd, String library, String identity, String cache)
      throws IOException;

  static native String pdfSource(long book, int page, int end, String filename) throws IOException;

  static native String epubSource(
      long book, int chapter, int start, int end, int readerPage, int paragraph, String filename)
      throws IOException;

  static native String editableFields(int fd, boolean pdf) throws IOException;

  static native String copySearchResult(
      long id,
      boolean pdf,
      int section,
      int start,
      int end,
      int nextEnd,
      String term,
      int flags,
      boolean surrounding,
      String filename,
      boolean cite)
      throws IOException;

  static native String savedSearches(String path, int action, String entry, boolean pdf)
      throws IOException;

  static native String metadataChanges(boolean pdf, String old, String values) throws IOException;

  /** Null when valid metadata cannot supply a filename. Invalid edits throw IOException. */
  static native String metadataFilename(
      boolean pdf, String old, String values, int order, boolean includeIsbn) throws IOException;

  static native void saveEditedBook(int fd, boolean pdf, String old, String values, String output)
      throws IOException;

  static final int EPUB_METADATA = 0, PDF_METADATA = 1, COMIC_METADATA = 2;

  static native String embeddedFields(int fd, int format, String library) throws IOException;

  static native void writeMetadata(int fd, int format, String name, String library, String output)
      throws IOException;

  static native String pdfInfo(long book, boolean contents) throws IOException;

  static native String pdfText(long book, int page) throws IOException;

  static native int[] imageSizes(long book, int page) throws IOException;

  static native int ocrSource(long book, int page) throws IOException;

  static native void setOcrSource(long book, int page, boolean recognized) throws IOException;

  static native boolean needsOcr(long book, int page, String language, boolean includeEmbedded)
      throws IOException;

  static native String storeOcr(
      long book, int page, String layout, String language, boolean includeEmbedded)
      throws IOException;

  static native String pdfRegion(
      long book,
      int page,
      float left,
      float top,
      float right,
      float bottom,
      int edge,
      String output)
      throws IOException;

  static native String epubQuotation(
      long book,
      int chapterA,
      int startA,
      int endA,
      int chapterB,
      int startB,
      int endB,
      String filename,
      java.util.function.IntPredicate progress)
      throws IOException;

  static native String readPassage(
      long book,
      boolean pdf,
      int first,
      int last,
      String filename,
      boolean withSource,
      java.util.function.IntPredicate progress)
      throws IOException;

  static native void extractRange(
      long book,
      boolean pdf,
      int first,
      int last,
      String output,
      java.util.function.IntPredicate progress)
      throws IOException;

  static native String extractFile(long book, boolean pdf, int section, int item, String output)
      throws IOException;

  static native String pdfPageInfo(long book, int page) throws IOException;

  static native int pdfPageNumber(long book, String query) throws IOException;

  static native String pdfLink(long book, int page, float x, float y) throws IOException;

  static native String pdfSelect(
      long book, int page, float x, float y, int endPage, float endX, float endY)
      throws IOException;

  static native String selectedPhrase(String text) throws IOException;

  static native void checkSearch(String term, int flags) throws IOException;

  static native String searchBatch(
      long book,
      boolean pdf,
      int section,
      String term,
      int flags,
      int from,
      int units,
      int limit,
      boolean following)
      throws IOException;

  static native String neighborMatch(
      long book,
      boolean pdf,
      int section,
      String term,
      int flags,
      int cursor,
      boolean forward,
      boolean following)
      throws IOException;

  static native float[] pdfMatch(long book, int page, int start, int end) throws IOException;

  static native long openComic(int fd, boolean zip, String cache) throws IOException;

  static native String comicInfo(long book, boolean details) throws IOException;

  static native byte[] comicPage(long book, int index) throws IOException;

  static native long openMarkdown(int fd, String name, String scratch, MarkdownImages images)
      throws IOException;

  static native long open(int fd, String identity, String cache) throws IOException;

  static native long[] progressIndex(long book) throws IOException;

  static native String outline(long book) throws IOException;

  static native String chapter(long book, int chapter) throws IOException;

  static native String readChapter(long book, int chapter, String fragment) throws IOException;

  static native String figures(long book) throws IOException;

  static native byte[] figure(long book, int chapter, int index) throws IOException;

  static native int[] pageItems(int[] starts, int[] figures, int length, boolean only);

  static native int[] pages(int[] ends, int[] bottoms, int height, int[] headings);

  static native void close(long book);

  private Native() {}
}
