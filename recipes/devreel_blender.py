"""Logs to the Devreel timeline from Blender.

Get it with: devreel recipe blender -o devreel_blender.py
Then, in Blender's Python (also through a Blender MCP server or `blender -b file.blend --python`):

    import sys; sys.path.append(r"C:/my-project")
    import devreel_blender as devreel
    devreel.PROJECT = r"C:/my-project"          # only needed if the .blend file is elsewhere
    devreel.shot("Crate with worn edges", subject="crate", tags="art/props")
    devreel.turntable("Crate turntable", subject="crate", seconds=4)

shot() renders through the scene's camera with the scene's render engine. Without a camera, or with
fit=True, a temporary one frames the visible meshes. turntable() needs ffmpeg and always uses a
temporary camera. The scene and its settings are put back afterwards.
"""

import math
import os
import shutil
import subprocess
import tempfile

import bpy
from mathutils import Vector

DEVREEL = "devreel"  # full path if Blender does not find it
PROJECT = ""  # folder of the project; default: folder of the .blend file


def shot(title, subject=None, tags=None, kind="note", body=None, agent="user", fit=False, size=None):
    """Render one picture and log it. Returns the entry id."""
    scene = bpy.context.scene
    with _Setup(size, fit or scene.camera is None) as s:
        return _add(s.render("shot"), title, subject, tags, kind, body, agent)


def turntable(title, subject=None, tags=None, kind="note", body=None, agent="user", seconds=4, fps=24, size=(1280, 720)):
    """Render the visible meshes from all sides as a looping clip and log it. Returns the entry id."""
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise RuntimeError("turntable needs ffmpeg on PATH")
    count = max(2, round(seconds * fps))
    with _Setup(size, True) as s:
        for i in range(count):
            s.orbit(i / count)
            s.render(f"{i:04d}")
        clip = os.path.join(s.dir, "turntable.mp4")
        _run([ffmpeg, "-nostdin", "-v", "error", "-y", "-framerate", str(fps), "-i", os.path.join(s.dir, "%04d.png"),
              "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p",
              "-movflags", "+faststart", clip])
        return _add(clip, title, subject, tags, kind, body, agent)


class _Setup:
    """Temporary camera and output settings; everything is restored on exit, also after an error."""

    def __init__(self, size, own_camera):
        self.size, self.own = size, own_camera

    def __enter__(self):
        self.scene = scene = bpy.context.scene
        self.dir = tempfile.mkdtemp(prefix="devreel-")
        self.camera = self.light = None
        self.before = []
        try:
            render, image = scene.render, scene.render.image_settings
            if hasattr(image, "media_type"):  # Blender 5: pictures and videos are separate
                self._set(image, "media_type", "IMAGE")
            self._set(image, "file_format", "PNG")
            self._set(image, "color_mode", "RGB")
            self._set(render, "filepath", "")
            self._set(render, "use_overwrite", True)
            if self.size:
                self._set(render, "resolution_x", self.size[0])
                self._set(render, "resolution_y", self.size[1])
                self._set(render, "resolution_percentage", 100)
            if self.own:
                self._frame()
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        for where, name, value in reversed(self.before):
            setattr(where, name, value)
        for thing in (self.camera, self.light):
            if thing:
                data = thing.data
                bpy.data.objects.remove(thing)
                (bpy.data.cameras if isinstance(data, bpy.types.Camera) else bpy.data.lights).remove(data)
        shutil.rmtree(self.dir, ignore_errors=True)

    def _set(self, where, name, value):
        self.before.append((where, name, getattr(where, name)))
        setattr(where, name, value)

    def _frame(self):
        scene = self.scene
        corners = [o.matrix_world @ Vector(c) for o in bpy.context.view_layer.objects
                   if o.type in {"MESH", "CURVE", "SURFACE", "META", "FONT"} and o.visible_get() and not o.hide_render
                   for c in o.bound_box]
        if not corners:
            raise RuntimeError("nothing visible to show")
        low = Vector(min(c[i] for c in corners) for i in range(3))
        high = Vector(max(c[i] for c in corners) for i in range(3))
        self.center = (low + high) / 2
        radius = max((high - low).length / 2, 1e-4)
        data = bpy.data.cameras.new("Devreel")
        self.camera = bpy.data.objects.new("Devreel", data)
        scene.collection.objects.link(self.camera)
        data.angle = math.radians(40)
        wide = scene.render.resolution_x / scene.render.resolution_y
        half = math.atan(math.tan(data.angle / 2) / max(wide, 1 / wide))
        self.distance = radius / math.sin(half) * 1.05
        data.clip_start, data.clip_end = self.distance / 1000, self.distance * 10
        self._set(scene, "camera", self.camera)
        if not any(o.type == "LIGHT" and o.visible_get() for o in bpy.context.view_layer.objects):
            sun = bpy.data.lights.new("Devreel", "SUN")
            sun.energy = 3
            self.light = bpy.data.objects.new("Devreel", sun)
            self.light.rotation_euler = (math.radians(50), 0, math.radians(20))
            scene.collection.objects.link(self.light)
        self.orbit(0.1)

    def orbit(self, turn):
        a, up = turn * math.tau, math.radians(22)
        way = Vector((math.sin(a) * math.cos(up), -math.cos(a) * math.cos(up), math.sin(up)))
        self.camera.location = self.center + way * self.distance
        self.camera.rotation_euler = way.to_track_quat("Z", "Y").to_euler()

    def render(self, name):
        path = os.path.join(self.dir, name + ".png")
        self.scene.render.filepath = path
        bpy.ops.render.render(write_still=True)
        return path


def _add(file, title, subject, tags, kind, body, agent):
    cmd = [DEVREEL, "add", title, "-k", kind, "-m", file, "--agent", agent]
    for flag, value in (("-s", subject), ("-t", tags), ("-b", body)):
        if value:
            cmd += [flag, value]
    folder = PROJECT or os.path.dirname(bpy.data.filepath)
    if not folder:
        raise RuntimeError("save the .blend file first, or set devreel_blender.PROJECT to the project folder")
    return _run(cmd, folder)


def _run(cmd, cwd=None):
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    done = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", creationflags=flags)
    if done.returncode:
        raise RuntimeError(done.stderr.strip() or f"{cmd[0]} failed")
    return done.stdout.strip()
