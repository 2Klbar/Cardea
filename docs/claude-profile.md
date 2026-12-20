# The Claude profile

`profiles/claude.json` is a ready-made profile for working with Claude: Claude Desktop and Claude Code, FreeCAD,
Google Chrome with Claude in Chrome, Firefox, and development tools. Import it once (`cardea profile import
profiles/claude.json`), then create sandboxes from it. The packages ship it in `/usr/share/cardea/profiles/`.

To take a newer version: import it again, with **Replace** in the manager (or `--replace`); each sandbox made from
it then shows **Review…** for an [update from the profile](concepts.md#update-from-the-profile), and a rebuild when
the changes need one.

## FreeCAD with Claude

Claude Desktop and Claude Code can drive FreeCAD in the same sandbox through the FreeCAD MCP server
([neka-nat/freecad-mcp](https://github.com/neka-nat/freecad-mcp)).

| Part | Where | Version |
|---|---|---|
| `uv` and `uvx` | Home package (mise) | Pinned in the profile |
| `freecad-mcp`, the MCP server | Home package (pipx): `~/.local/bin/freecad-mcp` | Pinned in the profile |
| The FreeCAD addon (**MCP Addon** workbench) | `~/.local/share/FreeCAD/Mod/FreeCADMCP` (FreeCAD 1.0; `…/FreeCAD/v1-1/Mod` for 1.1) | A pinned commit |
| Claude Desktop | `mcpServers.freecad` in `~/.config/Claude/claude_desktop_config.json` (your other settings kept) | — |
| Claude Code | The `freecad` server at user scope (`claude mcp list`) | — |
| The `freecad-scripts` skill ([github/awesome-copilot](https://github.com/github/awesome-copilot/tree/main/skills/freecad-scripts)) | `~/.claude/skills/freecad-scripts` | A pinned commit, with Cardea's corrections for FreeCAD 1.0 |
| `freecad`, a wrapper that starts FreeCAD on Wayland | `/usr/local/bin/freecad` (image) | The profile |
| `freecad-render`: images of a document without a window; the check that it opens in FreeCAD's interface | `/usr/local/bin/freecad-render` (image) | The profile |
| The `freecad-render` skill: what is installed, how to render, rules for Claude | `~/.claude/skills/freecad-render`, a link to the image's copy | The profile |

The first-start script sets these up; it is safe to run again and replaces the addon or the skill only when the
profile pins another commit (or other corrections). The corrections of `freecad-scripts` fix examples that fail in
FreeCAD 1.0: a Sketcher lock (`"Block"`), `import Fem`, the OBJ exporter's module, a recompute before a Draft
transform and a rectangle for `Draft.offset`, two FEM names, and a code block without its opening. The skill is read by Claude Code (Claude Desktop does not read skills from the home).

Use it:

1. Open FreeCAD. Its RPC server starts with it (the addon's **Auto-Start Server** is turned on the first time; you
   can turn it off in the **FreeCAD MCP** menu of the **MCP Addon** workbench). It listens on `127.0.0.1:9875`
   inside the sandbox only.
2. Open Claude Desktop (or `claude` in Claude Code) and ask, for example, "make a 20 mm cube in FreeCAD".

The server can run any Python code in FreeCAD, as the sandbox user: inside the sandbox, nothing more.

### FreeCAD on Wayland and rendering

FreeCAD 1.0 aborts when a 3D view opens on Wayland ("Must have a current GL context"): its Coin3D library looks
for an X11 (GLX) OpenGL context, while Qt on Wayland makes a working EGL one. The sandbox has no X server, so the
profile's `freecad` wrapper sets `COIN_GL_NO_CURRENT_CONTEXT_CHECK=1` (and `QT_QPA_PLATFORM=wayland` in a shell
that lacks it), for the menu entry and for FreeCAD started by Claude alike.

`freecad-render` draws images through FreeCAD's Python API (`freecadcmd`): it opens a copy of the document (the
file itself is never written), meshes the shown objects and draws them in software, with no window, OpenGL or GPU.
It checks that each image is not only background. It draws what FreeCAD's interface would show: visibility and
colours as the interface saved them (a PartDesign Body appears when its tip is shown); one colour per object
(colours per face and transparency are not drawn), orthographic views. The mesh is made once for all the views.

A file saved by `freecadcmd` has no interface data: FreeCAD's interface opens it with **every object hidden**, and
`freecad-render` draws the objects no other object uses (a Body for its features), in grey. Two options open FreeCAD's interface (a window
shows on your desktop):

| Option | What it does |
|---|---|
| `--make-visible` | Shows the objects no other object uses and their containers (a Body: the Body and its tip, its sketches and earlier steps hidden), and saves the file: the only option that writes it |
| `--check-open` | Opens the document and lists the objects it shows; exit code 1 when it shows none of the shapes |

```sh
freecad-render plate.FCStd --views iso,top,front --size 1600x900 --out renders/
freecad-render plate.FCStd --make-visible
freecad-render plate.FCStd --check-open
```

| Exit code | Meaning |
|---|---|
| 0 | Done |
| 1 | FreeCAD failed, an image is empty, or (`--check-open`) the interface shows none of the shapes |
| 2 | Bad arguments |
| 3 | FreeCAD did not finish within `--timeout` (300 s by default) |

## Google Chrome and Claude in Chrome

Chrome comes from Google's apt repository, added with the fingerprint of Google's signing key (the build stops if
the key differs). Like every Chromium-based app in a sandbox, it runs without its own internal sandbox: Chrome says
so in a bar under its address bar ("unsupported command-line flag: --no-sandbox"); the sandbox is the boundary.

The **Claude in Chrome** extension is installed with Chrome and kept by a managed policy of the sandbox's image
(`chrome://extensions` shows "Installed by your organization"); it does not touch the Chrome of your computer.
Claude Code (`/chrome`) and Claude Desktop write their own connection files in the sandbox home
(`~/.config/google-chrome/NativeMessagingHosts/`) the first time they connect.

The browser Claude drives is the **sandbox's own Chrome**: its own profile, cookies and sign-ins, never your
computer's browser. Sign in there to the sites Claude should use, and only to those.

Firefox stays available.
