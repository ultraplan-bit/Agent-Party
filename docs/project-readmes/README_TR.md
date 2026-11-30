# Agent Party

[English](../../README.md) | [简体中文](README_ZH.md) | [繁體中文](README_ZH-TW.md) | [日本語](README_JA.md) | [한국어](README_KO.md) | Türkçe | [Русский](README_RU.md) | [Deutsch](README_DE.md) | [Değişiklik geçmişi](../../CHANGELOG.md)

Agent Party; yapay zekâ ajanlarını, API sağlayıcılarını, MCP sunucularını, becerileri, istemleri, projeleri, oturumları ve kullanımı yöneten bir masaüstü uygulamasıdır. Desteklenen ajanlarda doğrudan bağlantı ve yerel yönlendirme sağlar.

## Kaynaktan derleme

[CONTRIBUTING.md](../../CONTRIBUTING.md) dosyasında belirtilen Node.js, pnpm, Rust ve sistem bağımlılıklarını kurup şu komutları çalıştırın:

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` uygulamayı açar; `pnpm build` yerel kurulum paketlerini oluşturur. Proje kendi imzalı dağıtım kanalını yapılandırana kadar otomatik güncellemeler kapalıdır. Agent Party paketleri henüz yayımlanmamıştır. Homebrew, AUR ve üst projenin kurulum paketleri bu projenin dağıtım kanalları değildir.

## Veriler ve yapılandırma

Varsayılan veri dizini `~/.agent-party`; `agent-party.db`, `settings.json`, günlükler ve yönetilen kaynakları içerir. Kurulu ve taşınabilir sürümler aynı varsayılan dizini kullanır. Veri konumu ayarlardan değiştirilebilir; cihaz ayarları kullanıcı ana dizininde kalır. URL şeması `agentparty://` biçimindedir. Diğer uygulamaların mevcut dizinleri otomatik olarak taşınmaz veya üzerlerine yazılmaz.

## Belgeler

[Belge dizini](../README.md) · [Kullanım kılavuzu](../user-manual/en/README.md) · [Katkı rehberi](../../CONTRIBUTING.md) · [Güvenlik](../../SECURITY.md) · [Değişiklik geçmişi](../../CHANGELOG.md)

## Proje ve kaynak

Agent Party, [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch) tarafından bağımsız olarak sürdürülür. [Üst projeden](https://github.com/farion1231/cc-switch) türetilmiştir; yapılandırma yönetimi, Profile, kaynak dağıtımı ve veri işleme bağımsız olarak geliştirilir. Üst projenin resmî dağıtımı değildir. Özgün MIT lisansı ve Jason Young telif hakkı bildirimi [LICENSE](../../LICENSE) içinde korunur. Kaynak kayıtları [UPSTREAM.md](../../UPSTREAM.md) içindedir. Depo URL adresi daha sonra ayrı olarak değiştirilecektir.
