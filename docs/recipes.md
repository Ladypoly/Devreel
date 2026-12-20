# Recipes

## Any running game or app

No script needed. The window title is enough:

```
devreel add "Cave lighting works" -s cave-level -m "shot:My Game"
```

Through MCP it is the same: `log` with `"media": ["shot:My Game"]`.

## Unity

1. Add the script to the project:

   ```
   devreel recipe unity -o Assets/Devreel/Devreel.cs
   ```

2. Log from the menu **Tools > Devreel > Log Screenshot**, or from code:

   ```csharp
   Devreel.Shot("Cave lighting works", subject: "cave-level", tags: "level/cave", kind: "milestone");
   ```

- In play mode it takes the game view with its UI. In edit mode it takes what the main camera sees, without overlay UI.
- An agent with a Unity MCP server can run that line through the server's "run C# code" tool. Add `agent: "claude"`. This costs fewer tokens than a screenshot tool, because no picture goes through the chat.
- Calls can stay in game code: builds leave them out.
- If Unity says it cannot start `devreel`, restart Unity Hub and Unity, or set `Devreel.Exe` to the full path.

## Blender

1. Put the script in the project folder:

   ```
   devreel recipe blender -o devreel_blender.py
   ```

2. In Blender's Python, or through a Blender MCP server:

   ```python
   import sys; sys.path.append(r"C:/my-project")
   import devreel_blender as devreel
   devreel.shot("Crate with worn edges", subject="crate", tags="art/props")
   devreel.turntable("Crate turntable", subject="crate")
   ```

3. Without opening Blender:

   ```
   blender -b crate.blend --python log_crate.py
   ```

- `shot` uses the scene's camera and render engine. `fit=True` frames the visible objects instead.
- `turntable` makes a looping clip and needs ffmpeg. With Cycles it can take long; switch to EEVEE or Workbench first.
- Cameras, lights and settings it adds are removed afterwards.

## Local models and other tools over HTTP

Anything that can send a web request can log. Start the background program once with `devreel brief`, then:

```
curl -s http://127.0.0.1:7340/add -H "content-type: application/json" -d '{"cwd":"C:/my-project","agent":"qwen","title":"Rain shader works","kind":"milestone","media":[{"path":"C:/my-project/rain.png"}]}'
```

- `cwd` (project folder) and `title` are required. Paths are absolute.
- Other fields: `tags` (list), `subject`, `body`, `links` (list).
- The answer is the entry id, or a sentence that says what is wrong.
- `shot:` and `rec:` do not work here. Use the command line for those.

A local model with a shell needs only `devreel add`. Set `DEVREEL_AGENT` to its name before starting it. A model with MCP over HTTP uses `http://127.0.0.1:7340/mcp?cwd=C:/my-project&agent=qwen`.

## Text for an agent that `devreel init` does not know

```
Log progress with: devreel add "<title>" -k <note|milestone|decision|bug|fix> -t <area/part> -s <thing shown> -m <picture>
Log when something visible works, a bug is found or fixed, or a decision is made. Run `devreel brief` first.
```
