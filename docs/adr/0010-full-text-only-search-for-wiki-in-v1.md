# Full-Text-Only Search for the Wiki in v1

The **Wiki** is searched only with PostgreSQL full-text search (a language-neutral, accent-insensitive configuration, because content mixes Portuguese and English), with no `pgvector` embeddings, although `laravel-rust`'s `search` feature supports hybrid search out of the box. Embeddings need an embedder: a direct LLM API, which v1 rules out (CLIs only), or a local model service that every instance would have to run. Instead, **Agents** retry with other terms and navigate the **Wiki** through its index of titles and one-line summaries and its `[[Title]]` links, in the "LLM Wiki" style where an **Agent** curates the pages. **AgentMemory** needs no search at all: it is one size-bounded document injected whole into the **Session**.

## Considered Options

- **Hybrid FTS + `pgvector` with RRF (`laravel::search`)**: Better recall for paraphrased questions, but it adds an embedding provider and its credentials, cost and outages to every write.

## Consequences

- Semantic search returns together with direct LLM providers in v2, as a new `embedding` column and a re-index, with no change to the `wiki_*` tool contract.
