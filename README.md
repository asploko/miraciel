<p align="center">
  <img src="assets/logo.png" width="128" height="128" alt="Miraciel logo">
</p>

<h1 align="center">Miraciel</h1>

<p align="center">
  Galeria e estúdio de edição de fotos nativo em Rust para Windows.<br>
  100% baseado nos seus arquivos e pastas reais, com visual escuro cinematográfico minimalista.
</p>

---

## Principais recursos

- **Pastas e arquivos reais (sem álbuns virtuais):** navegue direto pela árvore do disco com cartões de subpastas em mosaico 2×2, breadcrumbs clicáveis, criar pasta, mover, copiar, renomear, abrir no Explorer e enviar para a Lixeira do Windows.
- **Modo Foto Pura:** ao abrir uma imagem direto pelo Windows Explorer, o Miraciel abre instantaneamente exibindo **somente a foto** com controles flutuantes minimalistas só de ícones, auto-ocultação suave (2,2s) e carregamento silencioso das fotos vizinhas para navegar com `←`/`→`.
- **Editor não-destrutivo (Pro Studio):**
  - Exposição, Contraste, Brilho, Realces, Sombras, Saturação, Vibração, Temperatura, Matiz, Nitidez, Vinheta e ajuste **Auto**.
  - 10 filtros cinematográficos com prévia em miniatura e controle de intensidade.
  - Recorte interativo com proporções prontas (`Livre`, `Original`, `1:1`, `4:5`, `4:3`, `3:2`, `16:9`, `9:16`), rotação 90°, espelhamento e inclinação fina (`-45°` a `+45°`).
  - Censura rápida (**Desfoque**, **Pixelar** e **Tarja**) diretamente sobre a imagem.
  - Exportação para `JPEG`, `PNG`, `WebP` e `BMP` com redimensionamento, estimativa de tamanho e cópia direta para a área de transferência.
- **Reformulação em lote:** converta formatos, comprima, redimensione, corte em proporção e renomeie por tokens (`{nome}`, `{seq}`, `{data}`, `{largura}x{altura}`) em paralelo.
- **Visualizador padrão do Windows:** nos **Ajustes** do app, registre o Miraciel com um clique (sem precisar de permissão de administrador) para abrir `.jpg`, `.jpeg`, `.png`, `.webp`, `.bmp`, `.gif`, `.tif`, `.tiff` e `.ico` diretamente nele.
- **Interface minimalista Apple Pro:** janela sem barra nativa com controles geométricos próprios (`—`, `□`, `×`), cantos arredondados do Windows 11, vidro fosco real e alternância instantânea entre **Escuro Pro** e **Claro Keynote**.

## Download

Baixe o pacote pronto para Windows x64 na página de [**Releases**](https://github.com/asploko/miraciel/releases/latest):

1. Baixe `miraciel-v1.2.0-windows-x64.zip`.
2. Extraia **os dois arquivos juntos** na mesma pasta (`miraciel.exe` e `WebView2Loader.dll`).
3. Execute `miraciel.exe`.

> O Miraciel utiliza o Microsoft Edge WebView2 já presente no Windows 10/11. Dados e cache de miniaturas ficam em `%APPDATA%\Miraciel` e `%LOCALAPPDATA%\Miraciel`.

## Como compilar

Pré-requisitos: Rust toolchain para Windows (`x86_64-pc-windows-gnu` ou `msvc`).

```bash
# Executar testes unitários
cargo test

# Compilar executável otimizado (copia WebView2Loader.dll automaticamente)
cargo build --release
```

Os arquivos finais serão gerados em `target/release/` (`miraciel.exe` + `WebView2Loader.dll`).
