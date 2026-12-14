# WinOpt arayüzü için öneriler

Bu belge tasarım önerisidir. Mevcut davranış ve komutlar [kullanım rehberinde](MAP.md) yer alır.

## İlk değişiklik için önerimiz

Gizlilik ekranında iki ayar seçin ve listenin sonuna inin. Kullanıcının hangi ayarları seçtiğini, hangisinin yönetici izni istediğini ve bir sonraki adımda ne olacağını görebilmesi gerekir. Bu akışı önce tek bir katalogda doğrulayıp diğer beş kataloğa yayalım.

| Öncelik | Gözlem | Öneri | Nasıl sınarız? |
| --- | --- | --- | --- |
| 1 | Seçim, tarama ve onay denetimleri farklı satırlarda. | Seçim varken altta tek satır göster. Örneğin **3 seçili · 1 dikkat · 2 yönetici izni** ve **Değişiklikleri incele**. | Listeyi aşağı kaydır, aramayı değiştir. Filtre dışında kalan seçimler özette sayılsın ve **Seçilenleri göster** ile bulunabilsin. |
| 2 | Onay penceresindeki genel düğme hangi işlemin yapılacağını söylemiyor. | Etkilenecek ayarları, geri alma kapsamını ve yeniden başlatma gereksinimini göster. Onay düğmesini **3 ayarı uygula** gibi adlandır. Komutu genişletilebilir ayrıntıda tut. | Vazgeçince yazma yapılmasın. Önizlemeden sonra hedef değişirse yeniden inceleme istensin. Başarılı işlemden ilgili geri alma kaydına bir tıkla gidilsin. |
| 3 | Küçük pencerede kare süresi sonuçları ilk görünümün dışında. | Sonuç varsa FPS, %1 düşük FPS ve P99 satırını başlığın altına taşı. **Canlı ölçüm** ile **CSV ve geçmiş** arasında geçiş sun. Geniş alanda yan yana göster. | 960 × 610 ve 1180 × 800 boyutlarında üç değer de kaydırmadan okunabilsin. Geçişte seçili oyun ve karşılaştırma kaybolmasın. |
| 4 | Genel bakışta disk doluluğu ayar denetiminin altında. Çubukların anlamı fareyle üzerine gelince açıklanıyor. | Diski donanım özetiyle grupla. Kartlarda **3/4 grup eşleşiyor** ve varsa **1 öneri** yaz. İlk örnek beklenirken **Ölçülüyor**, kaynak yoksa **Veri yok** göster. | Birbirini dışlayan seçenekler bir kez sayılsın. Eksik sensör değeri sıfır gibi çizilmesin. |
| 5 | Dar alanda menünün devamını ve klavye kısayolunu fark etmek zor. | Etkin grubu görünür tut. Arama kutusundaki boşluklarla hizalanmış kısayolu ayrı bir **Ctrl+K** etiketi yap. Düğme ve giriş yüksekliklerini aynı satırda eşleştir. | Klavyeyle ayar bulma, seçme, inceleme, vazgeçme ve geri alma kaydına dönme akışında odak her adımda görünür olsun. |

## Üç değerlendirmenin ortak kararı

- **Neon** dikey boşlukları ve denetim boyutlarını tutarlı hale getirmeyi önerdi. **Astra** küçük pencerede sonuçları yukarı taşımayı önerdi. Önce sıralamayı ve boşlukları değiştirelim. Metni her ekranda küçültmek okunabilirliği azaltabilir.
- **Opus** seçim özetini sabitlemeyi ve izin gerekçelerini görünür kılmayı önerdi. Alanı korumak için çubuğu yalnızca seçim varken gösterelim. Risk açıklamasını ve yönetici iznini metinle verelim. Renk ve simge bu metni desteklesin.
- **Astra** mevcut otomatik önizlemeyi korumayı önerdi. Yeni bir zorunlu onay eklemek yerine ilk düğme incelemeyi başlatsın, son düğme değişikliği açıkça adlandırsın. Geri alma bağlantısı doğrudan yazmak yerine ilgili kaydı incelemeye açsın.

## Doğrulama

Her iki temayı %100, %125 ve %150 ölçekte sınayın. Aynı satırdaki denetimler arasında en fazla 2 piksel yükseklik farkı, en az 32 mantıksal piksel tıklama yüksekliği ve normal metinde en az 4,5:1 karşıtlık hedefleyin. Sonuçları örnek verilerle karşılaştırın. Yeni görünüm kapalı sayfalarda ek tarama başlatmamalı. Pencere simge durumuna küçüldüğünde canlı ölçüm durmalı.
