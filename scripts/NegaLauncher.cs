using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.CompilerServices;
using System.Text;

static class NegaLauncher
{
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

        var sb = new StringBuilder("-m nega");
        foreach (string a in args)
        {
            sb.Append(" \"");
            sb.Append(a.Replace("\"", "\\\""));
            sb.Append("\"");
        }

        var psi = new ProcessStartInfo
        {
            FileName = pyw,
            Arguments = sb.ToString(),
            WorkingDirectory = root,
            UseShellExecute = false,
            CreateNoWindow = true,
            WindowStyle = ProcessWindowStyle.Hidden
        };
        Process.Start(psi);
    }
}
