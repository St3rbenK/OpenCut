# Textos da loja

Troque "OpenCut" se o nome reservado for outro. Imagens nesta pasta: `logo-300.png` e as cinco capturas.

- **Categoria**: Foto e vídeo (Photo & video)
- **Preço**: grátis
- **Política de privacidade**: https://st3rbenk.github.io/OpenCut/privacidade.html
- **Site**: https://st3rbenk.github.io/OpenCut/
- **Suporte**: https://github.com/St3rbenK/OpenCut/issues

## Português (Brasil)

**Descrição curta**: Editor de vídeo com várias faixas, legendas automáticas, efeitos e exportação até 4K. Grátis, sem conta.

**Descrição**

Edite seus vídeos no seu computador, sem conta e sem enviar nada para a internet.

Monte o vídeo em várias faixas, com vídeos, fotos, músicas e narração. Corte, arraste, mude a velocidade, toque ao contrário e adicione transições. Use filtros, efeitos, máscaras, quadros-chave e remova fundos verdes ou azuis.

As legendas automáticas funcionam em 30 idiomas, no seu próprio computador, depois de baixar um modelo de voz (82, 264 ou 539 MB). Escolha um estilo pronto, destaque a palavra falada e mude várias legendas de uma vez.

Exporte em 16:9, 9:16, 1:1, 4:5 ou 4:3, em MP4 até 4K, GIF ou só o áudio.

A interface está em inglês. Este é um projeto de código aberto (licença MIT), feito pela comunidade a partir do OpenCut, e não é o aplicativo oficial do projeto original.

**Recursos**
- Várias faixas de vídeo, foto, texto e áudio
- Legendas automáticas em 30 idiomas, sem enviar o áudio
- 13 efeitos, 21 filtros, máscaras e quadros-chave
- 16 estilos de texto e destaque da palavra falada
- Remoção de fundo verde ou azul
- Exportação em MP4 até 4K, GIF ou só o áudio

**Palavras-chave**: editor de vídeo, legendas automáticas, cortar vídeo, reels, tiktok, shorts, timeline

## English

**Short description**: Multi-track video editor with automatic captions, effects and export up to 4K. Free, no account.

**Description**

Edit your videos on your own computer, with no account and nothing uploaded.

Build your video on several tracks, with videos, photos, music and narration. Cut, drag, change the speed, play clips backwards and add transitions. Use filters, effects, masks and keyframes, and remove green or blue backgrounds.

Automatic captions work in 30 languages, on your own computer, after you download a speech model (82, 264 or 539 MB). Pick a ready-made look, highlight the spoken word and restyle many captions at once.

Export in 16:9, 9:16, 1:1, 4:5 or 4:3, as MP4 up to 4K, GIF or sound only.

This is an open-source project (MIT license), made by the community from OpenCut. It is not the original project's official app.

**Features**
- Several tracks for video, photos, text and sound
- Automatic captions in 30 languages, without uploading the audio
- 13 effects, 21 filters, masks and keyframes
- 16 text looks and spoken-word highlighting
- Green or blue screen removal
- Export as MP4 up to 4K, GIF or sound only

**Keywords**: video editor, automatic captions, cut video, reels, tiktok, shorts, timeline

## Perguntas da análise

**Por que o aplicativo precisa de `runFullTrust`?**
> This is a classic Win32 desktop video editor packaged as MSIX. It needs full trust to run as a regular desktop app: it opens and saves media files the user picks, decodes and encodes video with bundled FFmpeg libraries, and draws with Direct3D. It installs no drivers or services and does not need administrator rights.

**Notas para quem testa (notes for certification)**
> No account needed. Choose New project, click Import and pick a video, then press the + on its thumbnail and Export. The microphone is only used by the voice-over button. Automatic captions first ask to download a speech model.
