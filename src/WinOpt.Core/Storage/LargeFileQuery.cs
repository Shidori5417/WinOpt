namespace WinOpt.Core.Storage;

public enum FileOrder { Largest, Smallest, Newest, Oldest, Extension }
public enum FileCategory { All, Video, Audio, Image, Archive, Document, Other }

public sealed record LargeFileQuery(AnalyzedFile[] Matches, long Bytes)
{
    public static LargeFileQuery Run(AnalyzedFile[] files, string search, FileCategory category,
        FileOrder order, CancellationToken token = default)
    {
        token.ThrowIfCancellationRequested();
        search = search.Trim();
        long bytes = 0;
        bool largestFirst = true;
        var results = new List<AnalyzedFile>();
        foreach (var file in files)
        {
            token.ThrowIfCancellationRequested();
            if (category != FileCategory.All && Classify(file.FullPath) != category) continue;
            if (search.Length != 0 && !Path.GetFileName(file.FullPath.AsSpan()).Contains(search, StringComparison.OrdinalIgnoreCase))
                continue;
            if (results.Count > 0 && results[^1].Bytes < file.Bytes) largestFirst = false;
            results.Add(file);
            bytes += file.Bytes;
        }
        // The scanner normally supplies largest-first input. Avoid sorting that view twice.
        IEnumerable<AnalyzedFile> sorted = order switch
        {
            FileOrder.Smallest => results.OrderBy(f => f.Bytes),
            FileOrder.Newest => results.OrderByDescending(f => f.Modified),
            FileOrder.Oldest => results.OrderBy(f => f.Modified),
            FileOrder.Extension => results.OrderBy(f => Path.GetExtension(f.FullPath), StringComparer.OrdinalIgnoreCase),
            FileOrder.Largest when !largestFirst => results.OrderByDescending(f => f.Bytes),
            _ => results
        };
        token.ThrowIfCancellationRequested();
        return new(sorted.ToArray(), bytes);
    }

    private static FileCategory Classify(string path) => Path.GetExtension(path).ToUpperInvariant() switch
    {
        ".MP4" or ".MKV" or ".MOV" or ".AVI" or ".WEBM" or ".WMV" or ".M4V" or ".MPEG" => FileCategory.Video,
        ".FLAC" or ".MP3" or ".WAV" or ".AAC" or ".OGG" or ".M4A" or ".OPUS" => FileCategory.Audio,
        ".JPG" or ".JPEG" or ".PNG" or ".WEBP" or ".GIF" or ".HEIC" or ".BMP" or ".TIFF" or ".RAW" => FileCategory.Image,
        ".ZIP" or ".7Z" or ".RAR" or ".GZ" or ".TAR" or ".XZ" or ".ISO" or ".CAB" => FileCategory.Archive,
        ".PDF" or ".TXT" or ".DOC" or ".DOCX" or ".XLS" or ".XLSX" or ".PPT" or ".PPTX" or ".CSV" => FileCategory.Document,
        _ => FileCategory.Other
    };
}
