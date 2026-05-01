#!/bin/bash

BUCKET_NAME="aic-binaries"
REGION="europe-west1"

gcloud config set project "$PROJECT_ID"

if ! gsutil ls -b gs://$BUCKET_NAME >/dev/null 2>&1; then
    echo "Creating bucket: $BUCKET_NAME..."
    gsutil mb -l $REGION gs://$BUCKET_NAME
fi

echo "Compiling Rust binaries..."
cross build --release --target x86_64-unknown-linux-musl

echo "Uploading binaries to $BUCKET_NAME..."
gsutil cp target/x86_64-unknown-linux-musl/release/aic gs://$BUCKET_NAME/aic
gsutil cp target/x86_64-unknown-linux-musl/release/aic_scheduler gs://$BUCKET_NAME/aic_scheduler

echo "Deployment to bucket complete."