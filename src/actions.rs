//! Every command the user can bind to a key. Keys live in assets/keymap.json (see keymap.rs);
//! the doc comments are what F1 shows.

use gpui::actions;

actions!(
    commander,
    [
        /// Up
        CursorUp,
        /// Down
        CursorDown,
        /// Mark and move up
        SelectUp,
        /// Mark and move down
        SelectDown,
        /// Page up
        PageUp,
        /// Page down
        PageDown,
        /// To the top
        CursorHome,
        /// To the bottom
        CursorEnd,
        /// Mark / unmark
        ToggleMark,
        /// Mark all
        MarkAll,
        /// Open
        Open,
        /// Parent folder
        GoUp,
        /// Other panel
        SwitchPanel,
        /// Swap panels
        SwapPanels,
        /// Same folder in the other panel
        SyncPanels,
        /// Show in left panel
        OpenLeft,
        /// Show in right panel
        OpenRight,
        /// Back
        Back,
        /// Forward
        Forward,
        /// Edit path
        EditPath,
        /// Show / hide hidden and system files
        ToggleHidden,
        /// Sort by name (again: reverse)
        SortByName,
        /// Sort by size (again: reverse)
        SortBySize,
        /// Sort by date (again: reverse)
        SortByModified,
        /// Sort by permissions (again: reverse)
        SortByPerms,
        /// Quick filter
        QuickFilter,
        /// New tab
        NewTab,
        /// Folder under the cursor in a new tab
        OpenInNewTab,
        /// Close tab
        CloseTab,
        /// Next tab
        NextTab,
        /// Previous tab
        PrevTab,
        /// Rename
        Rename,
        /// View
        View,
        /// Edit in external editor
        Edit,
        /// New file
        NewFile,
        /// Copy
        CopyFiles,
        /// Move
        MoveFiles,
        /// New folder
        MkDir,
        /// Move to trash
        Trash,
        /// Delete permanently
        Delete,
        /// Terminal here
        Terminal,
        /// Places: Home, bookmarks, disks
        Places,
        /// Bookmark / unbookmark folder
        Bookmark,
        /// Bookmarks
        Bookmarks,
        /// Add current folder here
        AddBookmark,
        /// New submenu
        NewSubmenu,
        /// Rename bookmark
        RenameBookmark,
        /// Remove bookmark
        RemoveBookmark,
        /// Move bookmark up
        MoveBookmarkUp,
        /// Move bookmark down
        MoveBookmarkDown,
        /// Cut bookmark (to move it)
        CutBookmark,
        /// Paste bookmark here
        PasteBookmark,
        /// Refresh
        Refresh,
        /// Close / cancel
        Cancel,
        /// Confirm
        Confirm,
        /// Quit
        Quit,
        /// Quit (asks first)
        Exit,
        /// Hex view
        ToggleHex,
        /// Text view
        ToggleText,
        /// Zoom in
        ZoomIn,
        /// Zoom out
        ZoomOut,
        /// Reset zoom
        ZoomReset,
        /// Keyboard shortcuts
        Help,
        /// Parent folder
        GoUpActive,
    ]
);
