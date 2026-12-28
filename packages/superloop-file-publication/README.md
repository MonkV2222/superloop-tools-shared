# File publication · `guide:filepublication:file-publication`

`superloop-file-publication` publishes caller-supplied bytes to files. The caller chooses `PublicationMode::Public` (0644) or `PublicationMode::Executable` (0755). On Unix, all permission and special mode bits are compared and the requested mode is set exactly; on other systems mode comparison and repair are inert.

`publish_file` compares bytes and mode, leaves a current destination untouched, repairs a mode-only difference in place without replacing bytes or changing their modification time, and stages changed bytes in a sibling temporary before replacement. `publish_batch` validates lexical destination uniqueness, creates parent directories, stages every changed member before finalization, and returns changes in input order. A staging failure leaves final destinations untouched; a later finalization failure may leave earlier members changed. A subsequent successful batch repairs that partial result. Both operations sync staged files but do not sync directories.

`publish_batch` compares the destinations by name before it writes anything, and `ensure_distinct_outputs` offers that comparison alone. Each name is made absolute with `std::path::absolute`, then `.` is removed and `..` resolved without looking at the filesystem. Two names that come out equal are refused. So is an empty name, or a relative one when the working directory cannot be read. Two spellings of one file can still pass, such as `Out.txt` and `out.txt` where the filesystem ignores case, and the later write then overwrites the earlier one. The crate does not check symlinks, hard links, mount identity or path custody.

Replacing a symbolic link replaces the link itself and leaves its target alone; a mode-only repair follows the link and changes the target's mode. Replacing a file creates a new file, so its owner, ACLs and hard links are not kept. If reading fails, we attempt staged replacement. On Linux replacement needs write and search permission on the directory and can succeed without write permission on the file. A program that has the file open keeps reading the old bytes. Other systems can refuse to replace a file that is open or read-only. The temporary name beside the destination has 26 characters, so its path can be too long even where a shorter final name would fit.

On Unix we request mode 0600 when creating the temporary file, before writing any bytes. We set the publication mode before syncing and renaming it.

Parent creation may survive staging failure. A process interrupted before a rename can leave a `.publication-staged-*` sibling, and later runs do not remove it. A multi-file batch is not a filesystem transaction, and no crash-durability guarantee is made. Callers must supply paths and bytes they trust and decide their own role and output policy.

The crate depends on `tempfile` and `thiserror` and emits no tracing events.
