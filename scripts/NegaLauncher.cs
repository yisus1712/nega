using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.CompilerServices;
using System.Text;

static class NegaLauncher
{
    // Enlace duro (mismo archivo, 0 MB extra) para que el servidor salga como Nega.exe en el
    // Administrador de tareas en vez de pythonw.exe.
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateHardLinkW(string lpFileName, string lpExistingFileName, IntPtr lpSecurityAttributes);

    [DllImport("version.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern uint GetFileVersionInfoSizeW(string lpFileName, IntPtr lpdwHandle);

    // La barra y el Administrador de tareas enseñan la descripción y el icono que el .exe lleva
    // dentro («Python»), no el nombre del archivo. Se cambian una vez: Nega y su icono.
    static void SinDescripcion(string exe, string root)
    {
        try
        {
            string marca = Path.Combine(Path.GetDirectoryName(exe), ".nega-recursos");
            if (GetFileVersionInfoSizeW(exe, IntPtr.Zero) == 0 && File.Exists(marca)) return;
            string ico = Path.Combine(root, "nega.ico");
            var psi = new ProcessStartInfo
            {
                FileName = exe,
                Arguments = "-m nega.winres" + (File.Exists(ico) ? " --icon \"" + ico + "\"" : "") + " \"" + exe + "\"",
                WorkingDirectory = root,
                UseShellExecute = false,
                CreateNoWindow = true,
                WindowStyle = ProcessWindowStyle.Hidden
            };
            using (var p = Process.Start(psi)) p.WaitForExit(3000);
        }
        catch { }
    }

    static string Alias(string exe)
    {
        try
        {
            string alias = Path.Combine(Path.GetDirectoryName(exe), "Nega.exe");
            if (File.Exists(alias) && File.GetLastWriteTimeUtc(alias) == File.GetLastWriteTimeUtc(exe))
                return alias;
            if (File.Exists(alias)) File.Delete(alias);
            if (CreateHardLinkW(alias, exe, IntPtr.Zero)) return alias;
        }
        catch { }
        return exe;
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    static void ShowMissingEnv(string pyw)
    {
        System.Windows.Forms.MessageBox.Show(
            "No se encontró el runtime de Nega en:\n" + pyw + "\n\nVuelve a ejecutar el instalador de Nega.",
            "Nega", System.Windows.Forms.MessageBoxButtons.OK, System.Windows.Forms.MessageBoxIcon.Error);
    }

    // Comillas compatibles con CommandLineToArgvW (barra invertida antes de comilla incluida).
    static string QuoteArg(string a)
    {
        if (string.IsNullOrEmpty(a)) return "\"\"";
        var sb = new StringBuilder("\"");
        int bs = 0;
        foreach (char c in a)
        {
            if (c == '\\')
            {
                bs++;
            }
            else if (c == '"')
            {
                sb.Append('\\', bs * 2 + 1);
                sb.Append('"');
                bs = 0;
            }
            else
            {
                if (bs > 0) { sb.Append('\\', bs); bs = 0; }
                sb.Append(c);
            }
        }
        if (bs > 0) sb.Append('\\', bs * 2);
        sb.Append('"');
        return sb.ToString();
    }

    [STAThread]
    static void Main(string[] args)
    {
        string root = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
        string pyw = Path.Combine(root, "runtime", "pythonw.exe");
        if (!File.Exists(pyw))
        {
            // instalación de desarrollo: el .venv sigue valiendo para arrancar desde el repo
            string devPyw = Path.Combine(root, ".venv", "Scripts", "pythonw.exe");
            if (File.Exists(devPyw))
                pyw = devPyw;
            else
            {
                ShowMissingEnv(pyw);
                return;
            }
        }

        string pywRun = Alias(pyw);
        SinDescripcion(pywRun, root);

        var sb = new StringBuilder("-m nega");
        foreach (string a in args)
        {
            sb.Append(' ');
            sb.Append(QuoteArg(a));
        }

        var psi = new ProcessStartInfo
        {
            FileName = pywRun,
            Arguments = sb.ToString(),
            WorkingDirectory = root,
            UseShellExecute = false,
            CreateNoWindow = true,
            WindowStyle = ProcessWindowStyle.Hidden
        };
        Process.Start(psi);
    }
}
