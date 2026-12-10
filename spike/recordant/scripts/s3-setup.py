# Creates the two buckets on a local S3-compatible server (moto or MinIO)
# and lets the browser PUT parts to quarantine and read their ETag.
import boto3
s3 = boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1",
                  aws_access_key_id="dev", aws_secret_access_key="dev")
for b in ("recordant-quarantine", "recordant-documents"):
    try: s3.create_bucket(Bucket=b)
    except s3.exceptions.BucketAlreadyOwnedByYou: pass
s3.put_bucket_cors(Bucket="recordant-quarantine", CORSConfiguration={"CORSRules": [{
    "AllowedOrigins": ["http://127.0.0.1:8000", "http://localhost:8000"],
    "AllowedMethods": ["PUT"], "AllowedHeaders": ["*"], "ExposeHeaders": ["ETag"], "MaxAgeSeconds": 3600}]})
print([b["Name"] for b in s3.list_buckets()["Buckets"]])
