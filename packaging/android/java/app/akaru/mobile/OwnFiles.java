package app.akaru.mobile;

import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.Locale;

public final class OwnFiles extends DocumentsProvider {
    private static final String OWN_ROOT = "own";
    private static final String TOP = "/";
    private static final String UNKNOWN_KIND = "application/octet-stream";
    private static final String[] ROOT_COLUMNS = {
        Root.COLUMN_ROOT_ID,
        Root.COLUMN_DOCUMENT_ID,
        Root.COLUMN_TITLE,
        Root.COLUMN_SUMMARY,
        Root.COLUMN_ICON,
        Root.COLUMN_FLAGS,
        Root.COLUMN_AVAILABLE_BYTES,
    };
    private static final String[] FILE_COLUMNS = {
        Document.COLUMN_DOCUMENT_ID,
        Document.COLUMN_DISPLAY_NAME,
        Document.COLUMN_MIME_TYPE,
        Document.COLUMN_FLAGS,
        Document.COLUMN_SIZE,
        Document.COLUMN_LAST_MODIFIED,
    };

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Cursor queryRoots(String[] columns) throws FileNotFoundException {
        MatrixCursor roots = new MatrixCursor(columns == null ? ROOT_COLUMNS : columns);

        roots.newRow()
                .add(Root.COLUMN_ROOT_ID, OWN_ROOT)
                .add(Root.COLUMN_DOCUMENT_ID, TOP)
                .add(Root.COLUMN_TITLE, "Akaru")
                .add(Root.COLUMN_SUMMARY, "Films, shows, manga and books")
                .add(Root.COLUMN_ICON, R.mipmap.akaru)
                .add(
                        Root.COLUMN_FLAGS,
                        Root.FLAG_LOCAL_ONLY
                                | Root.FLAG_SUPPORTS_CREATE
                                | Root.FLAG_SUPPORTS_IS_CHILD)
                .add(Root.COLUMN_AVAILABLE_BYTES, folder().getUsableSpace());

        return roots;
    }

    @Override
    public Cursor queryDocument(String id, String[] columns) throws FileNotFoundException {
        MatrixCursor files = new MatrixCursor(columns == null ? FILE_COLUMNS : columns);

        describe(files, existing(id));

        return files;
    }

    @Override
    public Cursor queryChildDocuments(String id, String[] columns, String order)
            throws FileNotFoundException {
        MatrixCursor files = new MatrixCursor(columns == null ? FILE_COLUMNS : columns);
        File[] children = existing(id).listFiles();

        if (children != null) {
            for (File child : children) {
                describe(files, child);
            }
        }
        files.setNotificationUri(getContext().getContentResolver(), childrenOf(id));

        return files;
    }

    @Override
    public String getDocumentType(String id) throws FileNotFoundException {
        return kind(existing(id));
    }

    @Override
    public boolean isChildDocument(String parent, String id) {
        try {
            return isInside(file(parent), file(id));
        } catch (FileNotFoundException refusal) {
            return false;
        }
    }

    @Override
    public ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal signal)
            throws FileNotFoundException {
        return ParcelFileDescriptor.open(existing(id), ParcelFileDescriptor.parseMode(mode));
    }

    @Override
    public String createDocument(String parent, String kind, String name)
            throws FileNotFoundException {
        File created = free(existing(parent), name);

        try {
            boolean made =
                    Document.MIME_TYPE_DIR.equals(kind) ? created.mkdir() : created.createNewFile();

            if (!made) {
                throw new FileNotFoundException(name);
            }
        } catch (IOException refusal) {
            throw missing(name, refusal);
        }

        return told(created);
    }

    @Override
    public String renameDocument(String id, String name) throws FileNotFoundException {
        File old = existing(id);
        File renamed = free(old.getParentFile(), name);

        if (isTop(old) || !old.renameTo(renamed)) {
            throw new FileNotFoundException(name);
        }

        return told(renamed);
    }

    @Override
    public void deleteDocument(String id) throws FileNotFoundException {
        File file = existing(id);

        if (isTop(file) || !delete(file)) {
            throw new FileNotFoundException(id);
        }
        told(file);
    }

    private File folder() throws FileNotFoundException {
        File folder = getContext().getExternalFilesDir(null);

        if (folder == null) {
            throw new FileNotFoundException(TOP);
        }

        return folder;
    }

    private File file(String id) throws FileNotFoundException {
        File folder = folder();
        File file = new File(folder, id);

        if (!isInside(folder, file)) {
            throw new FileNotFoundException(id);
        }

        return file;
    }

    private File existing(String id) throws FileNotFoundException {
        File file = file(id);

        if (!file.exists()) {
            throw new FileNotFoundException(id);
        }

        return file;
    }

    private File free(File folder, String name) throws FileNotFoundException {
        File file = new File(folder, name);

        if (name.contains("/") || !isInside(folder(), file)) {
            throw new FileNotFoundException(name);
        }

        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        String ending = dot > 0 ? name.substring(dot) : "";

        for (int number = 2; file.exists(); number++) {
            file = new File(folder, stem + " (" + number + ")" + ending);
        }

        return file;
    }

    private boolean isTop(File file) throws FileNotFoundException {
        return TOP.equals(id(file));
    }

    private String id(File file) throws FileNotFoundException {
        String folder = whole(folder());
        String path = whole(file);

        return path.equals(folder) ? TOP : path.substring(folder.length());
    }

    private void describe(MatrixCursor files, File file) throws FileNotFoundException {
        int flags = 0;

        if (file.isDirectory()) {
            flags |= Document.FLAG_DIR_SUPPORTS_CREATE;
        } else {
            flags |= Document.FLAG_SUPPORTS_WRITE;
        }
        if (!isTop(file)) {
            flags |= Document.FLAG_SUPPORTS_DELETE | Document.FLAG_SUPPORTS_RENAME;
        }

        files.newRow()
                .add(Document.COLUMN_DOCUMENT_ID, id(file))
                .add(Document.COLUMN_DISPLAY_NAME, isTop(file) ? "Akaru" : file.getName())
                .add(Document.COLUMN_MIME_TYPE, kind(file))
                .add(Document.COLUMN_FLAGS, flags)
                .add(Document.COLUMN_SIZE, file.isDirectory() ? null : file.length())
                .add(Document.COLUMN_LAST_MODIFIED, file.lastModified());
    }

    private String told(File changed) throws FileNotFoundException {
        getContext()
                .getContentResolver()
                .notifyChange(childrenOf(id(changed.getParentFile())), null);

        return id(changed);
    }

    private Uri childrenOf(String id) {
        return DocumentsContract.buildChildDocumentsUri(
                getContext().getPackageName() + ".files", id);
    }

    private static boolean delete(File file) {
        File[] children = file.listFiles();

        if (children != null) {
            for (File child : children) {
                if (!delete(child)) {
                    return false;
                }
            }
        }

        return file.delete();
    }

    private static boolean isInside(File folder, File file) throws FileNotFoundException {
        String path = whole(file);
        String top = whole(folder);

        return path.equals(top) || path.startsWith(top + File.separator);
    }

    private static String whole(File file) throws FileNotFoundException {
        try {
            return file.getCanonicalPath();
        } catch (IOException refusal) {
            throw missing(file.getName(), refusal);
        }
    }

    private static FileNotFoundException missing(String name, IOException cause) {
        FileNotFoundException missing = new FileNotFoundException(name);

        missing.initCause(cause);

        return missing;
    }

    private static String kind(File file) {
        if (file.isDirectory()) {
            return Document.MIME_TYPE_DIR;
        }

        String name = file.getName();
        String ending = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        String kind = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending);

        return kind == null ? UNKNOWN_KIND : kind;
    }
}
