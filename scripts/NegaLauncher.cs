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
            "No se encontró el entorno de Nega en:\n" + pyw + "\n\nVuelve a ejecutar el instalador de Nega.",
            "Nega", System.Windows.Forms.MessageBoxButtons.OK, System.Windows.Forms.MessageBoxIcon.Error);
    }

    [STAThread]
    static void Main(string[] args)
    {
        string root = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
        string pyw = Path.Combine(root, ".venv", "Scripts", "pythonw.exe");
        if (!File.Exists(pyw))
        {
            ShowMissingEnv(pyw);
            return;
        }

        string pywRun = Alias(pyw);

        var sb = new StringBuilder("-m nega");
        foreach (string a in args)
        {
            sb.Append(" \"");
            sb.Append(a.Replace("\"", "\\\""));
            sb.Append("\"");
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
