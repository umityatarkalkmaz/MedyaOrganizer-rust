# Media Organizer (Rust)

Bir dizini özyinelemeli tarayıp dosyaları türlerine göre düzenler, içerik bazlı
(SHA-256) yineleme tespiti yapar ve kaynak ağacı **güvenilmeyen girdi** olarak
ele alır.

[MedyaOrganizer](https://github.com/umityatarkalkmaz/MedyaOrganizer)'ın Rust ile
yeniden yazımı. Python sürümü bakım modunda; geliştirme burada sürüyor.

## Neden yeniden yazıldı

- **Çalıştırmak için hiçbir şey kurmak gerekmiyor.** Tek dosyalık binary.
- **Gerçekten çok platformlu.** Python sürümünün güvenlik modeli `os.O_NOFOLLOW`
  üzerine kuruluydu ve bu sabit Windows'ta bulunmuyor; orada ilk dosyada
  çökerdi. Rust sürümü Linux, macOS ve Windows'ta çalışır.
- **Testleri var.** Python tarafında hiç test yoktu. Buradaki testler önce
  yazıldı, kod sonra.

## Kurulum

[Releases](https://github.com/umityatarkalkmaz/MedyaOrganizer-rust/releases)
sayfasından işletim sisteminize uygun arşivi indirip açın. Ya da kaynaktan:

```bash
cargo build --release
```

## Kullanım

```bash
media-organizer --source /yol/kaynak --output /yol/hedef --mode folder
```

| Bayrak | Açıklama |
|---|---|
| `--source` | Taranacak dizin (varsayılan: geçerli dizin) |
| `--output` | Çıktı dizini (varsayılan: `<source>/OrganizedMedia`) |
| `--mode` | `flat` (tek klasör) veya `folder` (kategoriye göre alt klasör) |
| `--move` | Kopyalamak yerine taşır (onay ister) |
| `--skip-unmatched` | Tanınmayan uzantıları `other` yerine tamamen atlar |
| `--version` | Sürümü yazdırır |

Bayrak verilmezse gerekli bilgi sorulur. Cevap terminalden de gelebilir borudan
da — `echo folder | media-organizer` ile `--mode folder` aynı şeydir.

`--output` ile `--source` aynı dizin olamaz; farklı yazılmış olmaları (göreli yol,
sembolik bağlantı, büyük/küçük harf) bunu değiştirmez. Çıktı dizini kaynağın
içindeyse, nasıl yazılırsa yazılsın taranmaz.

`folder` modunda çıktıdaki bir kategori klasörü (örneğin `photo`) çıktı dizininin
dışına giden bir bağlantıysa program hiçbir dosyaya dokunmadan durur, klasörü ve
bağlantının hedefini yazar. Fotoğrafları başka bir diskte toplamak için bağlantı
yerine `--output` ile o diski gösterin.

## Desteklenen dosya türleri

| Kategori | Uzantılar |
|---|---|
| `photo` | jpg, jpeg, png, gif, bmp, webp, svg, heic, heif, tiff, tif, ico |
| `video` | mp4, mov, avi, mkv, webm, flv, wmv, m4v, mpg, mpeg |
| `document` | pdf, docx, doc, xlsx, xls, pptx, ppt, txt, md, rtf, odt, csv |
| `audio` | mp3, wav, flac, aac, ogg, m4a, wma |
| `archive` | zip, rar, 7z, tar, gz, bz2, xz, tgz |
| `code` | py, js, ts, jsx, tsx, html, css, json, go, rs, c, cpp, h, hpp, java, sh, yaml, yml, sql, php, rb, swift, kt |
| `design` | psd, ai, sketch, fig, xd, aseprite, ase, blend, indd |
| `font` | ttf, otf, woff, woff2 |
| `ebook` | epub, mobi, azw3 |
| `installer` | exe, msi, dmg, pkg, deb, appimage, apk |
| `other` | yukarıdakilerin dışındaki her şey (`--skip-unmatched` ile atlanabilir) |

## Yineleme tespiti

Aynı içeriğe sahip dosyalardan yalnızca ilki yerleştirilir. Atlananlar çıktı
dizinindeki `duplicates_report.txt` dosyasına yazılır; her çalıştırma zaman
damgalı bir `# run ...` başlığıyla dosyanın **sonuna eklenir**.

Karşılaştırma önce dosya boyutuna bakar: boyutu benzersiz olan bir dosya hiç
okunmaz ve hash'lenmez, çünkü farklı boyuttaki iki dosya aynı olamaz.

## Güvenlik davranışı

Kaynak dizin paylaşımlı bir klasör, indirilenler klasörü ya da açılmış bir arşiv
olabileceği için:

- Sembolik bağlantılar hiçbir zaman takip edilmez (ne dosya ne dizin olarak).
- Yalnızca normal dosyalar işlenir; fifo ve aygıt düğümleri atlanır ve asla
  açılmaz — kaynaktaki bir fifo çalışmayı kilitleyemez.
- Hedef dosya adları atomik olarak ayrılır: o yola yerleştirilmiş bir sembolik
  bağlantı (kırık olsa bile) yazmayı çıktı dizini dışına yönlendiremez.
- Kategori klasörü çıktı dizininin dışına giden bir bağlantıysa (Windows'ta
  junction dahil) çalışma başlamadan durur.
- setuid/setgid/sticky bitleri kopyaya taşınmaz.
- Dosya adlarındaki kontrol karakterleri log ve rapor çıktısında kaçışlanır.

Kodda `unsafe` yoktur; `Cargo.toml` bunu `forbid` ile derleyici düzeyinde
yasaklar.

## Python sürümünden farklar

Davranış Python sürümüyle birebir eşleşecek şekilde doğrulanır — aşağıdakiler
bilinçli istisnalardır:

| Fark | Gerekçe |
|---|---|
| Hata durumunda sıfırdışı çıkış kodu | Python hata yazıp 0 dönüyordu; script içinden çağrıldığında hata sessizce başarı sayılırdı |
| `--move` altında yinelenen kaynak dosya silinir | Python onu kaynakta bırakıyor, taşıma modunda birikiyorlardı. İçerik hedefte durduğu için veri kaybı olmaz |
| Dışarı giden bağlantı olan kategori klasöründe durma | Bağlantı izlenirse dosyalar çıktı dizininin dışına yazılır; önceki sürümler böyle yapıyordu |
| Cevapsız kalan soruda net hata | Python yakalanmamış `EOFError` ile traceback basıyordu |
| Tarama sırası isme göre sabit | Python bunu işletim sistemine bırakıyordu; aynı girdi her platformda aynı çıktıyı versin diye tanımlandı |
| `--version` | Binary dağıtıldığı için hangi yapının çalıştığı bilinebilmeli |

## Geliştirme

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
```

Testler derlenmiş binary'yi çalıştırır, kütüphane API'sini değil. Symlink,
fifo ve POSIX izin bitleri gibi platforma özgü davranışlar kendi testleriyle
korunur; Windows'ta symlink testi çalıştırılamazsa **atlanmaz, başarısız olur**
— doğrulanmamış bir güvenceyi yeşil göstermemek için.
