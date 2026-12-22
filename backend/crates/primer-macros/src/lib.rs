//! Deliberately narrow CRUD generation for Primer's UUID-owned resources.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, Ident, LitStr, parse_macro_input};

/// Generates a repository using literal SQLx queries. Only explicitly named
/// insert and patch fields can be written. Every lookup is owner-scoped.
///
/// Requires named fields including UUID `id` and `user_id`, and sibling
/// `Create<Model>` and `Update<Model>` DTOs. The caller must prepare SQLx
/// metadata against the actual migrated database.
#[proc_macro_derive(OwnedCrud, attributes(crud))]
pub fn owned_crud(input: TokenStream) -> TokenStream {
    expand(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn identifier(value: &str, span: Span) -> syn::Result<()> {
    let mut chars = value.chars();
    if !chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(syn::Error::new(span, "expected a lowercase SQL identifier"));
    }
    Ok(())
}

fn write_fields(value: &LitStr, allowed: &[String]) -> syn::Result<Vec<Ident>> {
    let mut result = Vec::new();
    for field in value.value().split(',').map(str::trim) {
        identifier(field, value.span())?;
        if field == "id" || field == "user_id" || !allowed.iter().any(|name| name == field) {
            return Err(syn::Error::new(value.span(), "invalid writable field"));
        }
        let ident = syn::parse_str::<Ident>(field)?;
        if result.contains(&ident) {
            return Err(syn::Error::new(value.span(), "duplicate writable field"));
        }
        result.push(ident);
    }
    Ok(result)
}

fn expand(input: &DeriveInput) -> syn::Result<Tokens> {
    let model = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            input,
            "OwnedCrud requires a struct",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            input,
            "OwnedCrud requires named fields",
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            input,
            "generic models are not supported",
        ));
    }

    let mut columns = Vec::new();
    for field in &fields.named {
        let ident = field
            .ident
            .as_ref()
            .ok_or_else(|| syn::Error::new_spanned(field, "expected named field"))?;
        let name = ident.to_string();
        identifier(&name, ident.span())?;
        columns.push(name);
    }
    if !columns.iter().any(|c| c == "id") || !columns.iter().any(|c| c == "user_id") {
        return Err(syn::Error::new_spanned(
            input,
            "id and user_id are required",
        ));
    }

    let mut table = None;
    let mut insert = None;
    let mut patch = None;
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("crud")) {
        attr.parse_nested_meta(|meta| {
            let slot = if meta.path.is_ident("table") {
                &mut table
            } else if meta.path.is_ident("insert") {
                &mut insert
            } else if meta.path.is_ident("patch") {
                &mut patch
            } else {
                return Err(meta.error("expected table, insert or patch"));
            };
            if slot.is_some() {
                return Err(meta.error("duplicate CRUD setting"));
            }
            *slot = Some(meta.value()?.parse::<LitStr>()?);
            Ok(())
        })?;
    }

    let table = table.ok_or_else(|| syn::Error::new_spanned(input, "missing CRUD table"))?;
    let table_name = table.value();
    identifier(&table_name, table.span())?;
    let insert = write_fields(
        &insert.ok_or_else(|| syn::Error::new_spanned(input, "missing insert fields"))?,
        &columns,
    )?;
    let patch = write_fields(
        &patch.ok_or_else(|| syn::Error::new_spanned(input, "missing patch fields"))?,
        &columns,
    )?;

    let projection = columns.join(", ");
    let insert_columns = insert
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let insert_params = (2..=insert.len() + 1)
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let assignments = patch
        .iter()
        .enumerate()
        .map(|(i, field)| format!("{field} = ${}", i + 3))
        .collect::<Vec<_>>()
        .join(", ");

    let select = LitStr::new(
        &format!("SELECT {projection} FROM {table_name} WHERE user_id = $1 AND id = $2"),
        table.span(),
    );
    let list = LitStr::new(
        &format!(
            "SELECT {projection} FROM {table_name} WHERE user_id = $1 ORDER BY id LIMIT $2 OFFSET $3"
        ),
        table.span(),
    );
    let create = LitStr::new(
        &format!(
            "INSERT INTO {table_name} (user_id, {insert_columns}) VALUES ($1, {insert_params}) RETURNING {projection}"
        ),
        table.span(),
    );
    let update = LitStr::new(
        &format!(
            "UPDATE {table_name} SET {assignments} WHERE user_id = $1 AND id = $2 RETURNING {projection}"
        ),
        table.span(),
    );
    let delete = LitStr::new(
        &format!("DELETE FROM {table_name} WHERE user_id = $1 AND id = $2"),
        table.span(),
    );
    let repo = format_ident!("{model}Repository");
    let create_dto = format_ident!("Create{model}");
    let update_dto = format_ident!("Update{model}");

    Ok(quote! {
        #[derive(Clone)]
        pub(crate) struct #repo {
            pool: ::sqlx::PgPool,
        }

        impl #repo {
            pub(crate) const fn new(pool: ::sqlx::PgPool) -> Self {
                Self { pool }
            }

            pub(crate) async fn find(&self, user_id: ::uuid::Uuid, id: ::uuid::Uuid)
                -> Result<#model, crate::error::Error>
            {
                ::sqlx::query_as!(#model, #select, user_id, id)
                    .fetch_optional(&self.pool).await?
                    .ok_or(crate::error::Error::NotFound)
            }

            pub(crate) async fn list(&self, user_id: ::uuid::Uuid, limit: i64, offset: i64)
                -> Result<Vec<#model>, crate::error::Error>
            {
                if !(1..=100).contains(&limit) || offset < 0 {
                    return Err(crate::error::Error::BadRequest);
                }
                Ok(::sqlx::query_as!(#model, #list, user_id, limit, offset)
                    .fetch_all(&self.pool).await?)
            }

            pub(crate) async fn insert(&self, user_id: ::uuid::Uuid, input: #create_dto)
                -> Result<#model, crate::error::Error>
            {
                Ok(::sqlx::query_as!(#model, #create, user_id, #( &input.#insert ),*)
                    .fetch_one(&self.pool).await?)
            }

            pub(crate) async fn update(&self, user_id: ::uuid::Uuid, id: ::uuid::Uuid, input: #update_dto)
                -> Result<#model, crate::error::Error>
            {
                ::sqlx::query_as!(#model, #update, user_id, id, #( &input.#patch ),*)
                    .fetch_optional(&self.pool).await?
                    .ok_or(crate::error::Error::NotFound)
            }

            pub(crate) async fn delete(&self, user_id: ::uuid::Uuid, id: ::uuid::Uuid)
                -> Result<(), crate::error::Error>
            {
                let result = ::sqlx::query!(#delete, user_id, id).execute(&self.pool).await?;
                if result.rows_affected() == 0 {
                    Err(crate::error::Error::NotFound)
                } else {
                    Ok(())
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_owner_as_writable() {
        let model = syn::parse_quote! {
            #[crud(table = "notes", insert = "user_id", patch = "content")]
            struct Note { id: Uuid, user_id: Uuid, content: String }
        };
        assert!(expand(&model).is_err());
    }

    #[test]
    fn generates_scoped_sql() {
        let model = syn::parse_quote! {
            #[crud(table = "notes", insert = "content", patch = "content")]
            struct Note { id: Uuid, user_id: Uuid, content: String }
        };
        let expanded = expand(&model).expect("valid CRUD definition").to_string();
        assert!(expanded.contains("WHERE user_id = $1 AND id = $2"));
        assert!(expanded.contains("UPDATE notes SET content = $3"));
        assert!(expanded.contains("VALUES ($1, $2)"));
    }
}

/// Generate CRUD for a two-column model scoped by (user_id, scope, key).
/// The caller supplies the SQL identifiers and Rust types. Bulk mutations and
/// PostgreSQL-specific upsert semantics remain in the feature repository.
#[proc_macro]
pub fn scoped_pair(input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(input with syn::punctuated::Punctuated::<Ident, syn::Token![,]>::parse_terminated);
    let args = args.into_iter().collect::<Vec<_>>();
    let [table, scope, scope_ty, key, key_ty, value, model] = args.as_slice() else {
        return syn::Error::new(
            Span::call_site(),
            "expected table, scope, ScopeType, key, KeyType, value, Model",
        )
        .into_compile_error()
        .into();
    };
    for name in [table, scope, key, value] {
        if let Err(error) = identifier(&name.to_string(), name.span()) {
            return error.into_compile_error().into();
        }
    }
    let create = format!(
        "
                INSERT INTO {table}
                    (user_id, {scope}, {key}, {value})
                VALUES ($1, $2, $3, $4)
            "
    );
    let update = format!(
        "
                UPDATE {table}
                SET {value} = $4
                WHERE user_id = $1
                AND {scope} = $2
                AND {key} = $3
            "
    );
    let list = format!(
        "
            SELECT {key}, {value}
            FROM {table}
            WHERE user_id = $1 AND {scope} = $2
            "
    );
    let find = format!(
        "
            SELECT {key}, {value}
            FROM {table}
            WHERE user_id = $1
              AND {scope} = $2
              AND {key} = $3
            "
    );
    let remove = format!(
        "
            DELETE FROM {table}
            WHERE user_id = $1
              AND {scope} = $2
              AND {key} = $3
            "
    );
    quote! {
        pub(crate) async fn insert(&self, user: &::uuid::Uuid, scope: &#scope_ty, row: &#model)
            -> Result<(), crate::error::Error> {
            ::sqlx::query!(#create, user, scope, &row.#key, &row.#value)
                .execute(&self.pool).await?;
            Ok(())
        }

        pub(crate) async fn update(&self, user: &::uuid::Uuid, scope: &#scope_ty, row: &#model)
            -> Result<(), crate::error::Error> {
            let result = ::sqlx::query!(#update, user, scope, &row.#key, &row.#value)
                .execute(&self.pool).await?;
            if result.rows_affected() == 0 { return Err(crate::error::Error::NotFound); }
            Ok(())
        }

        pub(crate) async fn list(&self, user: &::uuid::Uuid, scope: &#scope_ty)
            -> Result<Vec<#model>, crate::error::Error> {
            Ok(::sqlx::query_as!(#model, #list, user, scope).fetch_all(&self.pool).await?)
        }

        pub(crate) async fn find(&self, user: &::uuid::Uuid, scope: &#scope_ty, key: &#key_ty)
            -> Result<Option<#model>, crate::error::Error> {
            Ok(::sqlx::query_as!(#model, #find, user, scope, key).fetch_optional(&self.pool).await?)
        }

        pub(crate) async fn delete(&self, user: &::uuid::Uuid, scope: &#scope_ty, key: &#key_ty)
            -> Result<(), crate::error::Error> {
            let result = ::sqlx::query!(#remove, user, scope, key).execute(&self.pool).await?;
            if result.rows_affected() == 0 { return Err(crate::error::Error::NotFound); }
            Ok(())
        }
    }
    .into()
}
