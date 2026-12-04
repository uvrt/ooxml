- xlsx-agent: a declaration refused when it is set raises `DeclarationError`, and a write policy refused
  raises `PolicyError`, as 0.1 did (both subclasses of `ConfigurationError`), in place of a bare
  `ConfigurationError`.
