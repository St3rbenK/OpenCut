# Publicar na Microsoft Store

O workflow [Microsoft Store package](../../../../../.github/workflows/store-package.yml) monta o pacote
(`.msix`) com o programa de Windows de uma versão já publicada, instala e abre para conferir. Ele não envia
nada para a loja.

## Uma vez só

1. Crie a conta de desenvolvedor **individual** (grátis) em https://developer.microsoft.com/microsoft-store/register.
2. No [Partner Center](https://partner.microsoft.com/dashboard), crie um aplicativo do tipo MSIX e reserve o nome.
3. Em **Product identity**, copie os valores para as variáveis do repositório no GitHub
   (Settings > Secrets and variables > Actions > Variables). Não são segredos:

   | Variável | Campo no Partner Center |
   |---|---|
   | `STORE_IDENTITY` | Package/Identity/Name |
   | `STORE_PUBLISHER` | Package/Identity/Publisher (começa com `CN=`) |
   | `STORE_PUBLISHER_DISPLAY` | Package/Properties/PublisherDisplayName |
   | `STORE_DISPLAY` | O nome reservado |

## A cada versão

1. Depois de publicar a versão, rode **Microsoft Store package** na aba Actions.
2. Baixe o arquivo `store-package` do resultado e extraia o `.msix`.
3. No Partner Center, crie um envio (submission), mande o `.msix` em Packages e envie para análise. Na
   primeira vez, preencha também a página da loja com os textos e imagens de [listing](listing/listing.md).

O pacote sai sem assinatura de propósito: a loja assina. A loja também não aceita versão que comece com 0,
então a 0.12.0 aparece lá como 1.12.0.
