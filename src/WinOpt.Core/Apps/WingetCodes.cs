namespace WinOpt.Core.Apps;

public enum WingetResultKind
{
    Success,
    AlreadyInstalled,
    RebootRequired,
    NoUpdate,
    NotInstalled,
    NoApplicableInstaller,
    DownloadFailed,
    InstallerBusy,
    PackageInUse,
    HashMismatch,
    NotFound,
    Blocked,
    ElevationProhibited,
    AdminContextProhibited,
    RebootBeforeInstall,
    Cancelled,
    Failed,
}

/// <summary>winget cikis kodlari -> sonuc turu + Turkce aciklama (kaynak: winget-cli returnCodes.md).</summary>
public static class WingetCodes
{
    public const int NoApplicableInstaller = unchecked((int)0x8A150010);
    public const int DownloadFailed = unchecked((int)0x8A150008);
    public const int HashMismatch = unchecked((int)0x8A150011);
    public const int NoApplicationsFound = unchecked((int)0x8A150014);
    public const int NoManifestFound = unchecked((int)0x8A150017);
    public const int UpdateNotApplicable = unchecked((int)0x8A15002B);
    public const int PackageAlreadyInstalled = unchecked((int)0x8A150061);
    public const int RebootRequiredToFinish = unchecked((int)0x8A150109);
    public const int RebootRequiredForInstall = unchecked((int)0x8A15010A);
    public const int RebootInitiated = unchecked((int)0x8A15010B);
    public const int InstallAlreadyInstalled = unchecked((int)0x8A15010D);
    public const int PackageInUse = unchecked((int)0x8A150101);
    public const int InstallInProgress = unchecked((int)0x8A150102);
    public const int MsiInstallInProgress = 1618;
    public const int MsiRebootRequired = 3010;
    public const int MsiRebootInitiated = 1641;

    public static (WingetResultKind Kind, string Message) Describe(int code) => code switch
    {
        0 => (WingetResultKind.Success, "Başarılı"),
        PackageAlreadyInstalled or InstallAlreadyInstalled => (WingetResultKind.AlreadyInstalled, "Zaten kurulu"),
        RebootRequiredToFinish or RebootInitiated or MsiRebootRequired or MsiRebootInitiated
            => (WingetResultKind.RebootRequired, "Kuruldu; tamamlanması için yeniden başlatma gerekiyor"),
        RebootRequiredForInstall => (WingetResultKind.RebootBeforeInstall, "Kurulumdan önce yeniden başlatma gerekiyor"),
        UpdateNotApplicable => (WingetResultKind.NoUpdate, "Uygulanabilir güncelleme yok (zaten güncel)"),
        NoApplicationsFound => (WingetResultKind.NotInstalled, "Kurulu değil"),
        NoApplicableInstaller => (WingetResultKind.NoApplicableInstaller, "Bu sistem/kapsam için uygun kurucu yok"),
        DownloadFailed => (WingetResultKind.DownloadFailed, "İndirme başarısız (ağ veya sunucu engeli)"),
        HashMismatch => (WingetResultKind.HashMismatch, "Kurucu özeti (hash) uyuşmuyor; winget deposu güncellenene kadar atlandı"),
        NoManifestFound => (WingetResultKind.NotFound, "Paket winget deposunda bulunamadı"),
        PackageInUse => (WingetResultKind.PackageInUse, "Uygulama şu an çalışıyor; kapatıp tekrar deneyin"),
        InstallInProgress or MsiInstallInProgress => (WingetResultKind.InstallerBusy, "Başka bir kurulum sürüyor"),
        unchecked((int)0x8A150056) => (WingetResultKind.ElevationProhibited, "Kurucu yönetici olarak çalışmayı reddediyor; yönetici olmayan terminalden deneyin"),
        unchecked((int)0x8A15007D) => (WingetResultKind.AdminContextProhibited, "Kullanıcı kapsamındaki paket yönetici bağlamında işlenemiyor; yönetici olmayan terminalden deneyin"),
        unchecked((int)0x8A15003A) or unchecked((int)0x8A15010F) => (WingetResultKind.Blocked, "Grup ilkesi / kurumsal politika engelliyor"),
        unchecked((int)0x8A15001B) or unchecked((int)0x8A15001C) => (WingetResultKind.Blocked, "Microsoft Store politikayla engellenmiş"),
        unchecked((int)0x8A15001E) => (WingetResultKind.Failed, "Microsoft Store kurulumu başarısız"),
        unchecked((int)0x8A150046) => (WingetResultKind.Failed, "Kaynak sözleşmesi kabul edilmedi"),
        unchecked((int)0x8A150006) => (WingetResultKind.Failed, "Kurucu başlatılamadı (ShellExecute hatası)"),
        unchecked((int)0x8A150007) => (WingetResultKind.Failed, "Paket bildirimi bu winget sürümü için fazla yeni; Uygulama Yükleyicisi'ni (App Installer) güncelleyin"),
        1602 or unchecked((int)0x800704C7) => (WingetResultKind.Cancelled, "Kullanıcı iptal etti"),
        _ => (WingetResultKind.Failed, $"Kurulum başarısız (kod 0x{code:X8}; açıklama için: winget error {code})"),
    };
}
