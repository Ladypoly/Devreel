// Logs to the Devreel timeline from Unity. Put this file anywhere under Assets.
// Get it with: devreel recipe unity -o Assets/Devreel/Devreel.cs
//
//   Devreel.Shot("Cave lighting works", subject: "cave-level", tags: "level/cave", kind: "milestone");
//   Devreel.Shot("Boss intro", camera: introCamera, agent: "claude");
//
// Play mode: the game view with UI, at its size. Edit mode: what the camera sees, without overlay UI.
// Menu: Tools > Devreel > Log Screenshot.
// Runs in the editor only. Calls may stay in game code: builds skip them.

using System.Diagnostics;
using UnityEngine;
using Debug = UnityEngine.Debug;

public static class Devreel
{
#if UNITY_EDITOR
    /// Set this if Unity does not find devreel: programs see a changed PATH only after a restart.
    public static string Exe = "devreel";
#endif

    [Conditional("UNITY_EDITOR")]
    public static void Shot(string title, string subject = null, string tags = null, string kind = "note",
        string body = null, string agent = "user", Camera camera = null, int width = 1920, int height = 1080)
    {
#if UNITY_EDITOR
        if (Application.isPlaying && camera == null && !Application.isBatchMode)
        {
            var go = new GameObject("Devreel") { hideFlags = HideFlags.HideAndDontSave };
            go.AddComponent<Grabber>().Go = tex => Send(tex, title, subject, tags, kind, body, agent);
            return;
        }
        if (camera == null) camera = Camera.main;
#if UNITY_2022_2_OR_NEWER
        if (camera == null) camera = Object.FindAnyObjectByType<Camera>();
#else
        if (camera == null) camera = Object.FindObjectOfType<Camera>();
#endif
        if (camera == null) { Debug.LogError("Devreel: no camera in the scene"); return; }
        Send(Render(camera, width, height), title, subject, tags, kind, body, agent);
#endif
    }

#if UNITY_EDITOR
    static Texture2D Render(Camera camera, int width, int height)
    {
        var rt = RenderTexture.GetTemporary(width, height, 24, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB, 4);
        var target = camera.targetTexture;
        var active = RenderTexture.active;
        var tex = new Texture2D(width, height, TextureFormat.RGB24, false);
        try
        {
            camera.targetTexture = rt;
            camera.Render();
            RenderTexture.active = rt;
            tex.ReadPixels(new Rect(0, 0, width, height), 0, 0);
        }
        finally
        {
            camera.targetTexture = target;
            RenderTexture.active = active;
            RenderTexture.ReleaseTemporary(rt);
        }
        return tex;
    }

    static void Send(Texture2D tex, string title, string subject, string tags, string kind, string body, string agent)
    {
        var file = System.IO.Path.Combine(Application.temporaryCachePath, "devreel-" + System.Guid.NewGuid().ToString("N") + ".png");
        System.IO.File.WriteAllBytes(file, tex.EncodeToPNG());
        Object.DestroyImmediate(tex);
        var args = "add " + Quote(title) + " -k " + Quote(kind) + " -m " + Quote(file) + " --agent " + Quote(agent);
        if (!string.IsNullOrEmpty(subject)) args += " -s " + Quote(subject);
        if (!string.IsNullOrEmpty(tags)) args += " -t " + Quote(tags);
        if (!string.IsNullOrEmpty(body)) args += " -b " + Quote(body);
        try
        {
            var info = new ProcessStartInfo(Exe, args)
            {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
                WorkingDirectory = System.IO.Path.GetDirectoryName(Application.dataPath),
            };
            using (var p = Process.Start(info))
            {
                var error = p.StandardError.ReadToEndAsync();
                var id = p.StandardOutput.ReadToEnd().Trim();
                p.WaitForExit();
                if (p.ExitCode == 0) Debug.Log("Devreel: logged " + id);
                else Debug.LogError("Devreel: " + error.Result.Trim());
            }
        }
        catch (System.ComponentModel.Win32Exception)
        {
            Debug.LogError("Devreel: cannot start '" + Exe + "'. Install devreel and restart Unity, or set Devreel.Exe to its full path.");
        }
        finally
        {
            System.IO.File.Delete(file);
        }
    }

    /// One argument, quoted the way Windows and Mono split a command line.
    static string Quote(string s)
    {
        s = System.Text.RegularExpressions.Regex.Replace(s, "(\\\\*)\"", "$1$1\\\"");
        return "\"" + System.Text.RegularExpressions.Regex.Replace(s, "(\\\\+)$", "$1$1") + "\"";
    }

    class Grabber : MonoBehaviour
    {
        public System.Action<Texture2D> Go;

        System.Collections.IEnumerator Start()
        {
            yield return new WaitForEndOfFrame(); // UI is drawn by then
            var seen = ScreenCapture.CaptureScreenshotAsTexture();
            var tex = new Texture2D(seen.width, seen.height, TextureFormat.RGB24, false); // no see-through pixels
            tex.SetPixels32(seen.GetPixels32());
            Destroy(seen);
            Go(tex);
            Destroy(gameObject);
        }
    }

    [UnityEditor.MenuItem("Tools/Devreel/Log Screenshot")]
    static void FromMenu()
    {
        var scene = UnityEngine.SceneManagement.SceneManager.GetActiveScene().name;
        Shot(string.IsNullOrEmpty(scene) ? "Scene" : scene, subject: string.IsNullOrEmpty(scene) ? null : scene);
    }
#endif
}
