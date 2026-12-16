# Restic S3 qualification

The hosted workflow starts one disposable MinIO container with dropped
capabilities, a read-only root filesystem and bounded temporary storage.
An ephemeral loopback TLS proxy preserves S3 request signatures and presents
a fixture CA. The driver receives that CA through the protected
`s3_ca_file` inventory credential field. Production endpoints still require
HTTPS, and the optional CA must be a protected, canonical root-owned file.

The existing Restic live fixture is extended to initialize an S3 repository,
back up two site trees, restore one into an independent domain directory,
reject mismatched tags and source paths, and reject invalid S3 credentials.
The test uses test-only credentials and does not contact production.

The workflow qualifies the MinIO S3-compatible path only. AWS-specific behavior,
SFTP, native B2 and GCS remain unqualified. The fixture does not test a
provider's IAM policy or public certificate chain.
