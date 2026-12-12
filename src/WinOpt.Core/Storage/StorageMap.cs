namespace WinOpt.Core.Storage;

public sealed record StorageTile(FolderShare? Folder, long Bytes, double X, double Y, double Width, double Height);

public static class StorageMap
{
    // Map() returns descending sizes. Keep tiny siblings accessible in the full list.
    public static StorageTile[] Layout(FolderShare[] folders, double width, double height)
    {
        if (width <= 0 || height <= 0 || !double.IsFinite(width + height)) return [];
        var items = folders.TakeWhile(f => f.Bytes > 0).Take(12)
            .Select(f => new StorageTile(f, f.Bytes, 0, 0, 0, 0)).ToArray();
        if (items.Length == 0) return [];
        if (folders.Length > 12 && folders[12].Bytes > 0)
            items[^1] = items[^1] with { Folder = null, Bytes = folders.Skip(11).Sum(f => f.Bytes) };
        Split(0, items.Length, 0, 0, width, height);
        return items;

        void Split(int first, int end, double x, double y, double w, double h)
        {
            if (end - first == 1)
            {
                items[first] = items[first] with { X = x, Y = y, Width = w, Height = h };
                return;
            }
            double total = 0;
            for (int i = first; i < end; i++) total += items[i].Bytes;
            var mid = first + 1;
            double left = items[first].Bytes;
            while (mid < end - 1 && left + items[mid].Bytes / 2d < total / 2)
                left += items[mid++].Bytes;
            if (w >= h)
            {
                double cut = w * (left / total);
                Split(first, mid, x, y, cut, h);
                Split(mid, end, x + cut, y, w - cut, h);
            }
            else
            {
                double cut = h * (left / total);
                Split(first, mid, x, y, w, cut);
                Split(mid, end, x, y + cut, w, h - cut);
            }
        }
    }
}
