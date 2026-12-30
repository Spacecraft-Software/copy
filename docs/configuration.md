# Configuration Guide

`copy` supports flexible configuration through TOML files, allowing you to set default behaviors without specifying command-line flags every time.

## Table of Contents

- [Configuration File Locations](#configuration-file-locations)
- [Configuration Priority](#configuration-priority)
- [Managing Configuration](#managing-configuration)
- [Configuration Options](#configuration-options)
  - [Exclude Patterns](#exclude-patterns)
  - [Copy Settings](#copy-settings)
  - [Preserve Attributes](#preserve-attributes)
  - [Symlink Handling](#symlink-handling)
  - [Backup Settings](#backup-settings)
  - [Reflink (Copy-on-Write)](#reflink-copy-on-write)
  - [Progress Bar Customization](#progress-bar-customization)
  - [Theme](#theme)
  - [Accessibility](#accessibility)
- [Complete Configuration Example](#complete-configuration-example)
- [Use Cases](#use-cases)

## Configuration File Locations

`copy` looks for configuration files in the following locations (in order of priority):

1. **Project-level**: `./copyconfig.toml` (in the current directory)
2. **User-level**: `~/.config/copy/copyconfig.toml` (Linux/macOS)
3. **System-level**: `/etc/copy/copyconfig.toml` (Unix systems only)

## Configuration Priority

Settings are applied in the following order (later overrides earlier):
```
Defaults → System Config → User Config → Project Config → CLI Flags
```

**Example:**
- If `recursive = true` is set in user config
- But you run `copy` without `-r` flag
- The user config setting will be used

**CLI flags always override config files.**

If an existing config file cannot be read or parsed, `copy` reports the
configuration error and stops. It does not silently ignore invalid higher-priority
config files.

## Managing Configuration

### Initialize a New Config File

Create a config file with default settings:
```bash
copy config init
```

This creates `~/.config/copy/copyconfig.toml` with sensible defaults.

To overwrite an existing config:
```bash
copy config init --force
```

### View Current Configuration

See the effective configuration (merged from all sources):
```bash
copy config show
```

### View Config File Location

See which config file is being used:
```bash
copy config path
```

### Ignore All Config Files

Use the `--no-config` flag to ignore all configuration files:
```bash
copy --no-config source.txt dest.txt
```

### Use Custom Config File

Specify a custom config file location:
```bash
copy --config /path/to/custom.toml source.txt dest.txt
```

## Configuration Options

### Exclude Patterns

Exclude files and directories from being copied using glob patterns.
```toml
[exclude]
patterns = [
    "*.tmp",           # Exclude all .tmp files
    "*.log",           # Exclude all .log files
    "node_modules",    # Exclude node_modules directories
    ".git",            # Exclude .git directories
    "__pycache__",     # Exclude Python cache
    "*.pyc",           # Exclude Python bytecode
    "target/",         # Exclude Rust build directory
    ".DS_Store",       # Exclude macOS metadata
    "Thumbs.db",       # Exclude Windows thumbnails
]
```

**Pattern Syntax:**
- `*.ext` - Match files with extension
- `dirname` - Match directory by name (matches anywhere in path)
- `path/to/file` - Match relative path
- `/absolute/path` - Match absolute path
- `dir/` - Match directories (trailing slash)

**Multiple patterns per line:**
```toml
[exclude]
patterns = [
    "*.tmp, *.log, *.swp",  # Comma-separated patterns
]
```

**CLI Override:**
```bash
copy -e "*.tmp" -e "node_modules" source/ dest/
```

### Copy Settings

Control default copy behavior.
```toml
[copy]
parallel = 4              # Number of parallel copy operations
recursive = false            # Copy directories recursively
parents = false              # Use full source path under destination
force = false                # Replace destination files that cannot be opened
interactive = false          # No effect: copy always asks
resume = false               # Resume interrupted transfers
attributes_only = false      # Copy only attributes, not file data
remove_destination = false   # Remove destination before copying
```

**Explanation:**

- **`parallel`**: Number of files copied in parallel (default: 4)
  - Higher values = faster for many small files
  - Lower values = less resource usage

- **`recursive`**: Equivalent to `-r` flag
  - Set to `true` to always copy directories recursively

- **`parents`**: Equivalent to `--parents` flag
  - Preserves full source directory structure

- **`force`**: Equivalent to `-f` flag
  - Removes read-only files before copying

- **`interactive`**: Equivalent to `-i` flag
  - No effect, because `copy` always asks before overwriting. No config key
    turns the question off; only `--yes` on the command line does

- **`resume`**: Equivalent to `--resume` flag
  - Skips files that already exist and are identical

- **`attributes_only`**: Equivalent to `--attributes-only`
  - Useful for updating timestamps/permissions without copying data

- **`remove_destination`**: Equivalent to `--remove-destination`
  - Removes destination file before attempting to copy

**Example - Fast recursive copies by default:**
```toml
[copy]
recursive = true
parallel = 8
```

### Preserve Attributes

Control which file attributes are preserved during copy.
```toml
[preserve]
mode = "default"
```

**Available modes:**

- `"none"` - Don't preserve any attributes (fastest)
- `"default"` - Preserve mode, ownership, and timestamps (recommended)
- `"all"` - Preserve everything: mode, ownership, timestamps, links, context, xattr
- Custom: `"mode,timestamps"` - Preserve specific attributes

**Custom attribute combinations:**
```toml
[preserve]
mode = "mode,timestamps,ownership"
```

**Available attributes:**
- `mode` - File permissions (rwxr-xr-x)
- `ownership` - User and group ownership (requires privileges)
- `timestamps` - Modification and access times
- `links` - Preserve hard link relationships
- `context` - SELinux security context (Linux only)
- `xattr` - Extended attributes (platform-dependent)

**CLI Override:**
```bash
copy -p source.txt dest.txt                    # Default preservation
copy -p=mode,timestamps source.txt dest.txt    # Custom attributes
copy --attributes-only source.txt dest.txt     # Preserve all (no data copy)
```

### Symlink Handling

Configure how symbolic links are created and followed.
```toml
[symlink]
mode = "auto"       # How to create symlinks: "auto", "absolute", "relative"
follow = "never"    # When to follow symlinks: "never", "always", "command-line"
```

**Symlink Creation Mode (`mode`):**

- `"auto"` - Absolute if source is absolute, relative otherwise
- `"absolute"` - Always create absolute symlinks
- `"relative"` - Always create relative symlinks
- `""` (empty) - Don't create symlinks, copy normally

**Symlink Following (`follow`):**

- `"never"` - Never follow symlinks (equivalent to `-P`)
- `"always"` - Always follow symlinks (equivalent to `-L`)
- `"command-line"` - Follow only command-line symlinks (equivalent to `-H`)

**Examples:**
```toml
# Always create relative symlinks, never follow them
[symlink]
mode = "relative"
follow = "never"
```
```toml
# Follow symlinks and copy their targets
[symlink]
mode = ""
follow = "always"
```

**CLI Override:**
```bash
copy -s source/ dest/              # Auto symlink mode
copy -s=absolute source/ dest/     # Absolute symlinks
copy -s=relative source/ dest/     # Relative symlinks
copy -L source/ dest/              # Follow all symlinks
copy -P source/ dest/              # Don't follow symlinks
copy -H source/ dest/              # Follow command-line symlinks only
```

### Backup Settings

Automatically backup existing destination files.
```toml
[backup]
mode = "none"
```

**Available modes:**

- `"none"` - No backups (default)
- `"simple"` - Append `~` to filename (e.g., `file.txt~`)
- `"numbered"` - Use numbered backups (e.g., `file.txt.~1~`, `file.txt.~2~`)
- `"existing"` - Numbered if numbered backups exist, otherwise simple

**Examples:**
```toml
# Always create numbered backups
[backup]
mode = "numbered"
```

**Result:**
```
Original: important.txt
After copying:
- important.txt      (new file)
- important.txt.~1~  (old file backup)
```

**CLI Override:**
```bash
copy -b source.txt dest.txt              # Use existing mode
copy -b=numbered source.txt dest.txt     # Numbered backups
copy -b=simple source.txt dest.txt       # Simple backups
```

### Reflink (Copy-on-Write)

Enable copy-on-write (CoW) copies on supporting filesystems (Btrfs, XFS, APFS).
```toml
[reflink]
mode = "auto"
```

**Available modes:**

- `"auto"` - Use reflink if supported, fall back to regular copy
- `"always"` - Require reflink, fail if not supported
- `"never"` - Never use reflink
- `""` (empty) - Same as never

**Supported filesystems:**
- Linux: Btrfs, XFS (with reflink support)
- macOS: APFS
- Windows: ReFS (limited support)

**Benefits:**
- Instant copies (no data duplication)
- Space-efficient until files diverge
- Perfect for snapshots and backups

**Example:**
```toml
# Try to use reflink, fall back if not available
[reflink]
mode = "auto"
```

**CLI Override:**
```bash
copy --reflink source.txt dest.txt           # Auto mode
copy --reflink=always source.txt dest.txt    # Require reflink
copy --reflink=never source.txt dest.txt     # Disable reflink
```

### Progress Bar Customization

Customize the appearance and behavior of progress bars.
```toml
[progress]
style = "default"  # "default" or "detailed"

[progress.bar]
filled = "█"       # Character for filled portion
empty = "░"        # Character for empty portion
head = "▒"         # Character for progress head

[progress.color]
bar = ""           # Progress bar color. Empty: the color of the theme
message = ""       # Message text color. Empty: the terminal's own
```

**Progress Styles:**

- `"default"` - Simple progress: `Copying 45% ████░░░░ ETA:00:23`
- `"detailed"` - Detailed stats: `Copying: 42/100 ████░░░░ files 67% | 1.2GB/1.8GB | 45.3MB/s | Elapsed: 00:27 | ETA:00:16`

**Available Colors:**
`black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`

**Custom Progress Bar Appearance:**
```toml
[progress]
style = "detailed"

[progress.bar]
filled = "="
empty = "·"
head = ">"

[progress.color]
bar = "cyan"
message = "green"
```

**Result:**
```
Copying: 67/100 [=========================>·········] files 67% | 1.2GB/1.8GB | 45.3MB/s | Elapsed: 00:27 | ETA:00:16
```

### Theme

The colors of tags, of `copy config show` and of the progress bar come from a
theme.
```toml
[theme]
name = "tokyonight"  # Empty: see below
```

The first of these that names a known theme decides:

1. `--theme NAME`, then `name` in the config file
2. `active` under `[theme]` in `~/.config/steelbore/theme.toml`
3. The variable `SPACECRAFT_THEME`
4. `active` under `[theme]` in `/etc/steelbore/theme.toml`
5. `steelbore`, which is Steelbore Modern

An unknown name is passed over with a warning. The names are:

- Dark: `steelbore`, `steelbore-blue`, `steelbore-magnetar`,
  `steelbore-biolume`, `tokyonight`, `steelbore-hanzosteel`,
  `steelbore-blackpinkpanther`, `steelbore-green`, `steelbore-greenalt`,
  `steelbore-umbra-cvd`
- Light: `steelbore-navywhite`, `steelbore-dawn`, and each other dark name with
  `-light`, such as `tokyonight-light`
- `steelbore-mono`, which uses the terminal's own colors

All but the last have a variant ending in `-high-contrast`. Most have `-cvd` and
`-cvd-high-contrast` for color-vision deficiency. A variant is also chosen by:

- `NO_COLOR`: `steelbore-mono`
- `cvd = true` in a `theme.toml`: the `-cvd` variant
- Accessible mode, or `high-contrast = true` in a `theme.toml`: the
  `-high-contrast` variant

In a terminal, `-v` prints the theme in use and what decided it.

### Accessibility

Accessible mode is for screen readers and speech synthesizers.
```toml
[accessibility]
enabled = true
```

- Progress is a new line such as `Copying: 40%`, at most once per second.
  Nothing is redrawn.
- Questions and `-v` lines use words: `copied 'a' to 'b'`, not `'a' -> 'b'`.
- Colors have high contrast.

The first of these decides: `--accessible` or `--no-accessible`, the variable
`SPACECRAFT_A11Y` (`1` or `0`), `enabled` in the config file. If none is set,
`NO_COLOR`, `TERM=dumb` or GTK's accessibility modules (`gail` and `atk`) turn it
on.

Output into a pipe or a file keeps its usual form, because scripts read it. Only
`--accessible` on the command line changes it, for example for a synthesizer:
```bash
copy --accessible -v -r src/ dst/ 2>&1 | espeak-ng
```

## Complete Configuration Example

Here's a fully documented configuration file with common settings:
```toml
# copy configuration file

# Exclude patterns (glob syntax supported)
# Example: patterns = ["*.tmp", "*.log", "node_modules", ".git"]
[exclude]
patterns = [
    "*.tmp",
    "*.log",
    "*.swp",
    ".git",
    ".svn",
    "node_modules",
    "__pycache__",
    "*.pyc",
    "target",
    ".DS_Store",
    "Thumbs.db",
]

# Copy operation settings
[copy]
parallel = 4
recursive = false
parents = false
force = false
interactive = false
resume = false
attributes_only = false
remove_destination = false

# Preserve file attributes
# mode values: "none", "default", "all", or "mode,timestamps,ownership"
[preserve]
mode = "default"

# Symlink handling
# mode: "auto", "absolute", "relative"
# follow: "never" (-P), "always" (-L), "command-line" (-H)
[symlink]
mode = "auto"
follow = "never"

# Backup settings
# mode: "none", "simple" (~), "numbered" (~1~, ~2~), "existing"
[backup]
mode = "none"

# Copy-on-Write (reflink) settings
# mode: "auto", "always", "never"
[reflink]
mode = "auto"

# Progress bar settings
[progress]
style = "default"

# Progress bar characters
[progress.bar]
filled = "█"
empty = "░"
head = "▒"

# Empty: the color of the theme. Or: black, red, green, yellow, blue, magenta, cyan, white
[progress.color]
bar = ""
message = ""

# Color theme, such as "steelbore" or "tokyonight-light"
# Empty: the theme that the user or the system declares
[theme]
name = ""

# Output for screen readers. Decided by the environment when not set
[accessibility]
# enabled = true
```

## Use Cases

### 1. Development Environment

Skip common build artifacts and development files:
```toml
[exclude]
patterns = [
    "node_modules",
    "target",
    ".git",
    "*.pyc",
    "__pycache__",
    ".venv",
    "dist",
    "build",
]

[copy]
recursive = true
parallel = 8
```

### 2. Backup Solution

Preserve everything and create numbered backups:
```toml
[preserve]
mode = "all"

[backup]
mode = "numbered"

[copy]
recursive = true
resume = true

[reflink]
mode = "auto"  # Fast snapshots on supporting filesystems
```

### 3. Production Deployment

Numbered backups with careful preservation:
```toml
[copy]
force = false

[preserve]
mode = "mode,timestamps"

[backup]
mode = "numbered"
```

### 4. Fast Local Copies

Maximum speed with minimal preservation:
```toml
[copy]
parallel = 16
recursive = true

[preserve]
mode = "none"

[reflink]
mode = "always"  # Fail if reflink not available
```

### 5. Symlink Management

Work with symlink farms:
```toml
[symlink]
mode = "relative"
follow = "never"

[preserve]
mode = "all"
```

## Tips

1. **Start with defaults**: Run `copy config init` and modify from there
2. **Project-specific settings**: Create `./copyconfig.toml` in project roots
3. **Check effective config**: Use `copy config show` to see merged settings
4. **CLI always wins**: Command-line flags override all config files
5. **Test before committing**: Use `--no-config` to test without your settings

## Troubleshooting

**Config not being used?**
- Check location: `copy config path`
- Verify syntax: Ensure valid TOML
- Check permissions: File must be readable
- Fix reported parse or read errors; invalid config files are not ignored

**Unexpected behavior?**
- View effective config: `copy config show`
- Disable config: Use `--no-config` flag
- Check priority: Project > User > System

**Need per-project settings?**
- Create `./copyconfig.toml` in your project directory
- This overrides user and system configs

---

For more examples and usage patterns, see [Examples](examples.md).
