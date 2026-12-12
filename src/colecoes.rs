//! Coleções de filmes (Jogos Vorazes, Harry Potter...), como as do Jellyfin.
//!
//! Vêm do TMDB: cada filme traz a coleção a que pertence (`belongs_to_collection`). O filme guarda o ID da
//! coleção em `items.colecao_id`, e a tabela `colecoes` guarda o nome, a sinopse e a arte. Uma coleção só
//! aparece com pelo menos [`MIN_FILMES`] filmes no acervo: uma "coleção" de um filme só não agrupa nada.

use crate::{db::DbPool, metadata::ColecaoTmdb};
use tracing::warn;

/// Filmes que uma coleção precisa ter no acervo para aparecer.
pub const MIN_FILMES: i64 = 2;

/// ID estável da coleção (o mesmo para a coleção do TMDB em qualquer banco).
#[must_use]
pub fn id_da_colecao(tmdb_id: i64) -> String {
    crate::api::facets::stable_id("colecao", &tmdb_id.to_string())
}

/// ID da pasta virtual "Coleções" que reúne todas as coleções nos apps.
#[must_use]
pub fn id_da_pasta() -> String {
    crate::api::facets::stable_id("view", "colecoes")
}

/// Liga o filme à sua coleção (ou o desliga, se o TMDB não indica nenhuma) e registra a coleção nova.
pub async fn ligar(pool: &DbPool, item_id: &str, colecao: Option<&ColecaoTmdb>) {
    let id = colecao.map(|c| id_da_colecao(c.id));
    if let (Some(c), Some(id)) = (colecao, id.as_deref()) {
        let novo = sqlx::query("INSERT INTO colecoes (id, tmdb_id, nome) VALUES (?, ?, ?) ON CONFLICT(id) DO NOTHING")
            .bind(id)
            .bind(c.id)
            .bind(&c.nome)
            .execute(pool)
            .await;
        if let Err(e) = novo {
            warn!("{}", tf!(
                "Coleção {}: falha ao registrar: {}",
                "Collection {}: failed to register: {}",
                c.nome,
                e,
            ));
            return;
        }
    }
    if let Err(e) = sqlx::query("UPDATE items SET colecao_id = ? WHERE id = ?")
        .bind(id)
        .bind(item_id)
        .execute(pool)
        .await
    {
        warn!("{}", tf!(
            "Coleção do item {}: falha ao gravar: {}",
            "Collection of item {}: failed to save: {}",
            item_id,
            e,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_sao_estaveis_e_distintos() {
        assert_eq!(id_da_colecao(131_635), id_da_colecao(131_635));
        assert_ne!(id_da_colecao(131_635), id_da_colecao(1241));
        assert_ne!(id_da_colecao(1), id_da_pasta());
        assert_eq!(id_da_pasta().len(), 32);
    }
}
