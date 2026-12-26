using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

[assembly: AssemblyTitle("mOne")]
[assembly: AssemblyVersion("0.3.0.0")]

internal sealed class Window : Form
{
    readonly WebView2 view = new WebView2();
    readonly Process engine = new Process();
    readonly JavaScriptSerializer json = new JavaScriptSerializer();
    StreamWriter input;
    bool closing;
    bool loaded;

    [STAThread]
    static void Main()
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new Window());
    }

    Window()
    {
        Text = "mOne";
        Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        BackColor = Color.White;
        StartPosition = FormStartPosition.CenterScreen;
        var area = Screen.PrimaryScreen.WorkingArea;
        using (var g = CreateGraphics()) {
            var scale = g.DpiX / 96f;
            MinimumSize = new Size((int)(710*scale), (int)(510*scale));
            Size = new Size(Math.Min((int)(1200*scale), area.Width),
                            Math.Min((int)(810*scale), area.Height));
        }
        view.Dock = DockStyle.Fill;
        view.AllowExternalDrop = false;
        Controls.Add(view);
        Shown += Start;
        FormClosing += delegate {
            closing = true;
            if (input != null) input.Dispose(); // EOF cancels any pending job in Rust
            view.Dispose();
        };
    }

    static string Resource(string name)
    {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        using (var reader = new StreamReader(stream, Encoding.UTF8))
            return reader.ReadToEnd();
    }

    static string Document()
    {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("logo.png"))
        using (var data = new MemoryStream()) {
            stream.CopyTo(data);
            return Resource("index.html")
                .Replace("/*STYLE*/", Resource("style.css"))
                .Replace("/*ICONS*/", Resource("icons.js"))
                .Replace("/*APP*/", Resource("app.js"))
                .Replace("__LOGO__", Convert.ToBase64String(data.ToArray()));
        }
    }

    void Fail(string message)
    {
        if (closing) return;
        MessageBox.Show(this, message + "\n\nmOne.exe studio --terminal", "mOne",
            MessageBoxButtons.OK, MessageBoxIcon.Warning);
        Close();
    }

    async void Start(object sender, EventArgs args)
    {
        try {
            string exe = Path.GetFullPath(Path.Combine(Application.StartupPath, "..", "mOne.exe"));
            engine.StartInfo = new ProcessStartInfo(exe, "__desktop") {
                CreateNoWindow = true, UseShellExecute = false, RedirectStandardInput = true,
                RedirectStandardOutput = true, StandardOutputEncoding = new UTF8Encoding(false)
            };
            engine.OutputDataReceived += delegate(object s, DataReceivedEventArgs e) {
                if (closing || !IsHandleCreated) return;
                try {
                    BeginInvoke((Action)delegate {
                        if (closing) return;
                        if (e.Data == null) { Fail("mOne 工作进程已退出。"); return; }
                        Send(e.Data);
                    });
                } catch (InvalidOperationException) { }
            };
            engine.Start();
            input = new StreamWriter(engine.StandardInput.BaseStream, new UTF8Encoding(false));
            input.AutoFlush = true;
            engine.BeginOutputReadLine();

            var store = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                     "mOne", "WebView");
            var environment = await CoreWebView2Environment.CreateAsync(null, store);
            if (closing) return;
            await view.EnsureCoreWebView2Async(environment);
            if (closing) return;
            var web = view.CoreWebView2;
            web.Settings.AreHostObjectsAllowed = false;
            web.Settings.AreDefaultContextMenusEnabled = false;
            web.Settings.AreDevToolsEnabled = false;
            web.Settings.AreBrowserAcceleratorKeysEnabled = false;
            web.Settings.IsGeneralAutofillEnabled = false;
            web.Settings.IsPasswordAutosaveEnabled = false;
            web.Settings.IsStatusBarEnabled = false;
            web.Settings.IsZoomControlEnabled = false;
            web.Settings.IsWebMessageEnabled = true;
            web.NewWindowRequested += (s,e) => e.Handled = true;
            web.PermissionRequested += (s,e) => e.State = CoreWebView2PermissionState.Deny;
            web.NavigationStarting += delegate(object s, CoreWebView2NavigationStartingEventArgs e) {
                // NavigateToString starts with an internal data URI, then
                // commits as about:blank. Only allow that initial document.
                if (loaded || e.IsUserInitiated || e.IsRedirected ||
                    (e.Uri != "about:blank" && !e.Uri.StartsWith("data:text/html", StringComparison.OrdinalIgnoreCase)))
                    e.Cancel = true;
                else loaded = true;
            };
            web.WebMessageReceived += Receive;
            web.NavigateToString(Document());
        } catch (Exception e) {
            Fail("请检查 mOne 文件是否齐全、是否已安装 Microsoft Edge WebView2。\n" + e.Message);
        }
    }

    void Send(string response)
    {
        if (loaded && !closing && view.CoreWebView2.Source == "about:blank")
            view.CoreWebView2.PostWebMessageAsJson(response);
    }

    void Receive(object sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        if (!loaded || closing || e.Source != "about:blank" || view.CoreWebView2.Source != "about:blank") return;
        try {
            var text = e.TryGetWebMessageAsString();
            if (text.Length > 64000 || text.IndexOfAny(new char[]{'\r','\n'}) >= 0) return;
            var request = json.Deserialize<Dictionary<string, object>>(text);
            if (request["cmd"] as string == "browse") {
                using (var folder = new FolderBrowserDialog()) {
                    folder.Description = "mOne · 选择本地项目 / Choose a project";
                    folder.ShowNewFolderButton = true;
                    var selected = folder.ShowDialog(this) == DialogResult.OK ? folder.SelectedPath : null;
                    Send(json.Serialize(new {id=request["id"],data=selected}));
                }
            } else {
                input.WriteLine(text);
            }
        } catch (Exception) { Fail("mOne 无法连接工作进程。"); }
    }
}
